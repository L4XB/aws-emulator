// SPDX-License-Identifier: CC0-1.0

//! The COMMAND plane of an agent runtime: the shell a caller's command line is performed in
//! when it is sent to one of this plane's runtimes.
//!
//! `InvokeAgentRuntimeCommand` carries "the shell command to execute on the agent runtime.
//! This command is executed in the runtime environment and its output is streamed back to
//! the caller" (`smithy_query(query="doc", shape="InvokeAgentRuntimeCommandRequestBody",
//! member="command")`), so the command is PERFORMED here rather than stored.
//!
//! The line is an ARGUMENT VECTOR rather than shell text: its words are read with POSIX
//! quoting (`shell-words`, the reader this workspace reads every other caller-supplied command
//! line with) and the first of them names the PROGRAM the runtime runs, with the words after it
//! as its arguments — RECORDED: nothing in a word is expanded, split or globbed, and no
//! operator in one sequences anything, because the runtime runs the words and no shell stands
//! between it and them. A caller that wants a shell's own evaluation names a shell and hands it
//! a program (`/bin/sh -c '<program>'`), and THAT program is performed by the one bounded,
//! session-local POSIX shell this workspace drives for every service whose API carries
//! caller-supplied shell text (`service_common::posix_shell_session`), which parses it with the
//! POSIX/bash grammar and performs its commands in this process. NO HOST PROCESS IS STARTED —
//! nothing here names `std::process::Command` or any other spawn — no host `PATH` is resolved,
//! no host file is opened and no socket is reached: a command naming a program that session
//! does not provide does not run at all and is reported the way a shell reports that.
//!
//! What the command can reach is the RUNTIME SESSION it runs in and nothing else: the
//! session's own filesystem ([`super::RuntimeSessionRecord::session_files`]), handed to the
//! shell before the line runs and taken back out of it afterwards — so a file one command
//! wrote is a file the next command of the same session reads, and no command can see
//! another session's — and the environment variables the deployed runtime version configures
//! ([`super::DeployedAgent::environment`]), which are the environment the runtime gives
//! anything running in it.
//!
//! Which PROGRAMS the line may name is the container's fact rather than the shell's: a command
//! runs in the container the deployed version is served out of, so the programs that container
//! provides — the interpreter of the managed runtime it is an installation of above all — are
//! programs the command resolves and runs ([`super::runtime_container_programs`]), beside the
//! shell's own utilities.
//!
//! What the shell answers is what the stream reports: the lines the command wrote to standard
//! output, the lines it wrote to standard error, and the status it exited with — `0` for a
//! command that succeeded, the shell's own status for one that failed, and the status a shell
//! answers for a command it could not run when the program a line names is not one of the
//! shell's own utilities. A line whose OWN program the session provides nothing for did not run
//! at all, which is reported apart from the status it came to
//! ([`RuntimeCommandRun::unresolved_program`]), because an API that answers for the runtime
//! rather than for the shell answers those two differently.

use std::collections::{BTreeMap, BTreeSet};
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
/// than by the command. One LINE may carry as much as a whole run may hold
/// ([`MAX_PRODUCED_OUTPUT_BYTES`]), because a command whose output is one block of bytes
/// (`head -c <n> /dev/zero`) writes it as one line with no newline in it at all — and that
/// allowance, not this ceiling, is what bounds the run.
///
/// The COUNT is what the per-line bookkeeping costs rather than what the output comes to, so it
/// is set far above the lines a run's own byte allowance can pay for at any ordinary line
/// length: every byte a command wrote travels on the stream, and a run that produces more than
/// the plane may deliver is REFUSED on its total ([`response_past_the_cap_message`]) rather than
/// answered with a silently clipped stream, which a count low enough to bind before that
/// allowance would have made of a command that writes its output a short line at a time.
const MAX_OUTPUT_LINES: usize = 1_048_576;
/// See [`MAX_OUTPUT_LINES`].
const MAX_OUTPUT_LINE_BYTES: usize = MAX_PRODUCED_OUTPUT_BYTES;

/// The most bytes of one stream ONE `contentDelta` of an answer carries.
///
/// RECORDED: a command's output does not arrive as a single event holding the lot — the runtime
/// reads what the program writes as it is produced and hands each bounded piece on, so output
/// past one piece arrives as SEVERAL increments in order, and a client reading the stream sees
/// the output grow rather than waiting for all of it. The pieces of one stream concatenated are
/// exactly what the command wrote.
pub const MAX_DELTA_BYTES: usize = 32_768;

/// One stream's output as the bounded pieces it travels in: each piece carries at most
/// [`MAX_DELTA_BYTES`] and the pieces concatenated are `text` exactly.
///
/// A stream the command wrote nothing on has no piece at all, so it carries no increment
/// rather than an empty one. A piece ends on a character boundary: an increment is a text
/// member of the event, so half a character can never be put on one.
#[must_use]
pub fn output_deltas(text: &str) -> Vec<&str> {
    let mut pieces: Vec<&str> = Vec::new();
    let mut rest = text;
    while rest.len() > MAX_DELTA_BYTES {
        // The last character boundary at or below the bound.
        let mut at = MAX_DELTA_BYTES;
        while at > 0 && !rest.is_char_boundary(at) {
            at -= 1;
        }
        if at == 0 {
            // Nothing could be taken without splitting a character, which no UTF-8 text
            // reaches (a character is four bytes at most): the remainder travels whole.
            break;
        }
        let (piece, tail) = rest.split_at(at);
        pieces.push(piece);
        rest = tail;
    }
    if !rest.is_empty() {
        pieces.push(rest);
    }
    pieces
}

/// The most bytes one invocation's ANSWER may carry, both streams together.
///
/// RECORDED: a command whose output comes to more than this is not answered with a stream at
/// all — the runtime reports the total it came to and refuses it
/// ([`response_past_the_cap_message`]).
pub const MAX_RESPONSE_BYTES: usize = 104_857_600;

/// How this plane words a run whose output is past [`MAX_RESPONSE_BYTES`].
///
/// RECORDED, and the whole sentence is fixed text around the two numbers in it: `total` is what
/// the run's own output came to, and the maximum is the published cap itself.
#[must_use]
pub fn response_past_the_cap_message(total: usize) -> String {
    format!(
        "Total response size of {total} bytes exceeds the maximum allowed size of \
         {MAX_RESPONSE_BYTES} bytes"
    )
}

/// How many bytes one command may HOLD for its answer, over everything one run holds at once.
///
/// An EMULATOR ceiling, and the one figure every bound of a run's bytes below is set from: it is
/// the delivery cap plus the margin that lets a run PAST the cap be seen as past it (a run is
/// refused by its own total, so the total has to be observed before it can be reported, and a
/// ceiling at the cap itself would clip every over-cap run to exactly the cap and leave nothing
/// to report).
///
/// It is a per-RUN allowance rather than a ceiling per place a run holds bytes
/// ([`::service_common::posix_shell_session::ShellSession::holding_at_most`]): a caller's own
/// line chooses how many of those places are live — a pipeline's stages, a substitution nested
/// inside another — so one allowance over all of them is what makes the figure the line cannot
/// multiply. With the run slots this endpoint performs at once
/// (`MAX_CONCURRENT_COMMANDS`, 4), the whole command plane of this service holds at most four
/// times this much at once.
const MAX_PRODUCED_OUTPUT_BYTES: usize = MAX_RESPONSE_BYTES + 8 * 1024 * 1024;

/// The longest command line one invocation may carry, which is the published maximum of the
/// member that carries it (`InvokeAgentRuntimeCommandRequestBody$command`, `@length` 1..65536;
/// source: `smithy_query(query="shape",
/// shape="InvokeAgentRuntimeCommandRequestBody")`).
///
/// A MODELLED figure rather than one of this emulator's own: a command inside that length is one
/// this API takes, so it is performed rather than reported as a line the shell could not read.
const MAX_COMMAND_BYTES: usize = 65_536;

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
/// How many DIRECTORIES the filesystem of one runtime session holds at once, and how many
/// bytes their paths come to.
///
/// The same kind of ceiling for the other half of what a session's filesystem is made of: the
/// directories a command makes are held in this process's memory between the calls of one
/// session, so how many of them one session may keep is decided here. The count is well above
/// the depth and the breadth a deployment's own tree comes to, so a command that organises its
/// work in directories is performed rather than refused, and the byte ceiling is what keeps a
/// session's share of this process proportional to a stated figure however long the paths a
/// caller chooses are.
pub(crate) const MAX_COMMAND_DIRECTORIES: usize = 1_024;
/// See [`MAX_COMMAND_DIRECTORIES`].
pub(crate) const MAX_COMMAND_DIRECTORY_BYTES: usize = 64 * 1024;

/// How many levels of directories a filesystem the deployment MOUNTS into the runtime holds
/// below its own mount point ([`super::DeployedAgent::mount_paths`]).
///
/// RECORDED, and the filesystem's own capacity rather than a ceiling of this emulator's: such
/// a mount holds directories nested this deep, and the create of one level below that is
/// refused BY THE MOUNT for want of room — the `No space left on device` a filesystem with
/// nothing left answers — while the levels already made stay readable. It is the mounted
/// filesystem's figure and not the session's: the writable storage the runtime gives the
/// deployed code ([`COMMAND_WORKING_DIRECTORY`]) is not one of these filesystems and nests as
/// deeply as the paths it holds allow.
pub(crate) const MAX_MOUNTED_DIRECTORY_LEVELS: usize = 200;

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
    /// The status this run ended with: the program's own where it reached its own end, and
    /// [`PLATFORM_ENDED_EXIT_CODE`] where the RUNTIME ended it for passing the time the
    /// invocation allowed it, because no program of it chose a status then.
    pub exit_code: i32,
    /// The program the COMMAND LINE itself named that the runtime provides nothing for, and
    /// `None` for a line whose own commands all named a program the session provides.
    ///
    /// A command that names no program of the runtime is not performed at all
    /// ([`::service_common::posix_shell_session::ShellSession::unresolved_program`]), which is
    /// what tells it from a program that ran and exited non-zero: the two are different answers
    /// of this API rather than one status.
    pub unresolved_program: Option<String>,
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

    /// How many bytes this run's answer would carry: both streams together, which is what the
    /// response-size cap is about ([`MAX_RESPONSE_BYTES`]).
    #[must_use]
    pub fn response_bytes(&self) -> usize {
        self.stdout.len().saturating_add(self.stderr.len())
    }

    /// Whether this run produced more than one answer may carry, and so is refused rather than
    /// streamed.
    #[must_use]
    pub fn past_the_response_cap(&self) -> bool {
        self.response_bytes() > MAX_RESPONSE_BYTES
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

/// The FILESYSTEM one runtime session's calls work over: the files it holds and the
/// directories it has.
///
/// One value rather than two, so what a command is handed and what it leaves behind travel
/// together — a filesystem is both halves, and a caller that kept only the files would lose
/// the directories one command made before the next one resolved a path under them.
#[derive(Debug, Clone, Default)]
pub struct SessionFilesystem {
    pub files: BTreeMap<String, String>,
    pub directories: BTreeSet<String>,
}

/// The names a POSIX shell provides as SPECIAL BUILT-IN utilities, which are the shell's own
/// and name no program a filesystem holds: "break", ":", "continue", ".", "eval", "exec",
/// "exit", "export", "readonly", "return", "set", "shift", "times", "trap", "unset" (POSIX
/// XCU, "Special Built-In Utilities").
///
/// A command LINE is an argument vector rather than shell text ([`run_runtime_command`]), so the
/// first word of one names a program to run: a word naming one of these names nothing the
/// runtime can run at all, because the name belongs to a shell and not to an executable. A
/// caller that means the built-in invokes a shell explicitly and writes it in that shell's
/// program.
const SHELL_SPECIAL_BUILT_INS: [&str; 15] = [
    "break", ":", "continue", ".", "eval", "exec", "exit", "export", "readonly", "return", "set",
    "shift", "times", "trap", "unset",
];

/// What the runtime reports on standard error for a command line whose program it could not
/// run, which is `execvp`'s own `ENOENT`.
const NO_SUCH_PROGRAM: &str = "No such file or directory";

/// The status such a command line ends with.
///
/// RECORDED: a line naming a program nothing can be executed for writes a diagnostic on
/// standard error, writes nothing on standard output and the stream closes `COMPLETED` with
/// this code — the runtime reports the failure of its own attempt to run the line rather than a
/// shell's command-search status.
const EXEC_FAILED_EXIT_CODE: i32 = 1;

/// The exit code a command the RUNTIME ended reports.
///
/// `ContentStopEvent$exitCode` is documented as "an exit code of 0 indicates successful
/// execution, -1 indicates a platform error, and values greater than 0 indicate
/// command-specific errors" (source: `smithy_query(query="shape", shape="ContentStopEvent")`),
/// so a command the platform itself cut short for passing the time the invocation allowed it
/// reports this value rather than any status of the program's own: nothing of the program
/// chose a status, and the negative value is what says so.
pub const PLATFORM_ENDED_EXIT_CODE: i32 = -1;

/// The WORDS `command` names, as POSIX quoting spells an argument vector — and `None` for a
/// line whose quoting does not close, out of which no vector can be read.
///
/// `shell-words` is the maintained reader of that quoting, and the one this workspace reads
/// every other caller-supplied command line with. Nothing is EXPANDED: a parameter, a
/// substitution or an operator inside a word stays the characters it is, because the words are
/// an argument vector and not a program.
#[must_use]
fn command_words(command: &str) -> Option<Vec<String>> {
    ::shell_words::split(command).ok()
}

/// Perform `command` in the runtime session whose filesystem is `filesystem`, with
/// `environment` as the environment the runtime gives it, `mounts` as the paths the
/// deployment's filesystems are mounted at, allowing it `allowed` of the time its own waits
/// state it took.
///
/// The command line is an ARGUMENT VECTOR, not shell text: its words are read with POSIX
/// quoting ([`command_words`]) and the first of them names the program the runtime runs, with
/// the words after it as that program's arguments. There is no implicit shell, so nothing in a
/// word is expanded, split or globbed and no operator in one sequences anything — a caller that
/// wants a shell's own evaluation names a shell and hands it a program
/// (`/bin/sh -c '<program>'`), which the session then performs as that shell would.
///
/// `filesystem` is left holding the filesystem as the command left it, so the next call of the
/// same session reads what this one wrote, walks the directories it made and finds a removal
/// gone from it. A file whose bytes are not text is not in it at all: a shell reads and writes
/// text, so the filesystem is text.
///
/// The session runs over the FILESYSTEM of its runtime's container rather than over a bare set
/// of paths: it has directories of its own and a working directory to resolve a relative path
/// against, so a command changing directory, asking which one it is in, or writing under a
/// directory it made is performed exactly as it is in the container — and the device every
/// POSIX environment discards a stream to is there to be written to. The filesystems the
/// DEPLOYMENT configures are mounted where it says they are
/// ([`super::DeployedAgent::mount_paths`]), so a command writing under one of those paths
/// writes under a directory that is there, exactly as it does in the container — and each of
/// them holds the nesting such a filesystem holds and no more
/// ([`MAX_MOUNTED_DIRECTORY_LEVELS`]): a directory below that is refused for want of room,
/// which the session's own storage is not bounded by.
///
/// `runtime` is the `AgentManagedRuntimeType` the version this command was sent to was deployed
/// on, which is what the container it runs in is an installation of: the programs that
/// container provides are therefore programs this line may name
/// ([`super::runtime_container_programs`]).
pub fn run_runtime_command(
    command: &str,
    runtime: &str,
    environment: &BTreeMap<String, String>,
    filesystem: &mut SessionFilesystem,
    mounts: &[String],
    allowed: Duration,
) -> RuntimeCommandRun {
    // The vector the line names. A word naming one of the shell's own special built-ins names
    // no program at all, so nothing is run for it: the runtime reports what its attempt to run
    // the line came to, and the session's filesystem is left exactly as it was.
    let words = command_words(command);
    if let Some(program) = words.as_ref().and_then(|words| words.first()) {
        if SHELL_SPECIAL_BUILT_INS.contains(&program.as_str()) {
            return RuntimeCommandRun {
                stdout: String::new(),
                stderr: format!("{program}: {NO_SUCH_PROGRAM}\n"),
                exit_code: EXEC_FAILED_EXIT_CODE,
                unresolved_program: None,
                timed_out: false,
                slept: Duration::ZERO,
            };
        }
    }
    // The line the session performs: the vector's own words, each quoted so the session reads
    // back exactly the word the vector holds and expands nothing of it — the one rendering of
    // an argument vector as a line this workspace uses. A line no vector could be read out of
    // is handed to the session as it was written, which reports it the way a shell reports a
    // line it could not read.
    let line = match words.as_ref() {
        Some(words) => ::shell_words::join(words.iter().map(String::as_str)),
        None => command.to_string(),
    };
    let mut tree = ShellVolume::new(VolumeLimits {
        // What the session's filesystem may hold, which is what the records of a session hold
        // between its calls.
        files: MAX_COMMAND_FILES,
        bytes: MAX_COMMAND_TREE_BYTES,
        directories: MAX_COMMAND_DIRECTORIES,
        ..VolumeLimits::default()
    })
    // One COUNTED read of a character device (`head -c <n> /dev/zero`) answers what it asked
    // for, up to as much as one command of this session may produce at all: an answer of this
    // API carries up to [`MAX_RESPONSE_BYTES`], so a command reading a block that size out of a
    // device is a command this runtime performs.
    .reading_devices_up_to(MAX_PRODUCED_OUTPUT_BYTES);
    tree.add_discarding_device(NULL_DEVICE);
    tree.make_directories(COMMAND_WORKING_DIRECTORY);
    // The filesystems the deployment configures are mounted at the paths it names, so those
    // directories are part of the runtime's filesystem whether or not any command has written
    // under them yet — each holding its own nesting and no more
    // ([`MAX_MOUNTED_DIRECTORY_LEVELS`]).
    for mount_path in mounts {
        tree.make_directories(mount_path);
        tree.bound_nesting_under(mount_path, MAX_MOUNTED_DIRECTORY_LEVELS);
    }
    // Then the session's own: the directories its earlier commands made, before the files
    // they hold.
    for path in &filesystem.directories {
        tree.make_directories(path);
    }
    for (path, text) in &filesystem.files {
        tree.put_file(path, text);
    }
    let mut session = ShellSession::in_volume(
        environment.clone(),
        SessionConfig {
            statuses: Statuses::default(),
            bounds: Bounds {
                // What the filesystem may hold is the volume's own; the total time a command
                // may STATE is the longest an invocation may allow one, so the allowance below
                // is what ends it. How long the LINE may be is the member's own published
                // maximum ([`MAX_COMMAND_BYTES`]).
                files: MAX_COMMAND_FILES,
                file_bytes: MAX_COMMAND_FILE_BYTES,
                tree_bytes: MAX_COMMAND_TREE_BYTES,
                command_bytes: MAX_COMMAND_BYTES,
                sleep_seconds: u64::try_from(MAX_COMMAND_TIMEOUT_SECONDS).unwrap_or(0),
                // What ONE stage of a pipeline hands the stage after it. As much as one
                // command may hold at all: the whole point of a pipeline here is to carry a
                // command's output to the next program, and an answer of this API may carry
                // up to [`MAX_RESPONSE_BYTES`] of it, so a stage producing that much is one
                // this runtime performs rather than one the pipe drops. What bounds the SUM
                // of the live captures, however many a line opens, is the run's own allowance
                // ([`MAX_PRODUCED_OUTPUT_BYTES`], applied below).
                substitution_bytes: MAX_PRODUCED_OUTPUT_BYTES,
                // What one EXPANSION of the line, and one line of expansions, may come to, for
                // the same reason: a value a command's own line expands — the text a variable
                // holds, what a `for` walks over — travels into the output the answer carries,
                // so an expansion inside the run's allowance is one this runtime performs
                // rather than one clipped to a separate, smaller figure.
                expansion_bytes: MAX_PRODUCED_OUTPUT_BYTES,
                line_expansion_bytes: MAX_PRODUCED_OUTPUT_BYTES,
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
    // What one command may hold for its answer at once, over the whole of one run: the
    // captures of its pipelines and its substitutions and both streams it writes, together
    // ([`MAX_PRODUCED_OUTPUT_BYTES`]) — so no form of a caller's line multiplies a ceiling.
    // The line ceiling above admits a single block that size, and this is what bounds the run.
    .holding_at_most(MAX_PRODUCED_OUTPUT_BYTES)
    .allowing_time(allowed);

    // The programs the CONTAINER provides, which a command naming one of them runs: a runtime
    // whose container this emulator holds no engine for installs none, and for it the line
    // resolves against the shell's own utilities alone.
    if let Some(programs) = super::runtime_container_programs(runtime) {
        session = session.with_environment_programs(programs);
    }

    let status = session.run(&line);
    let timed_out = session.ended_for_time();
    // A command the RUNTIME ended chose no status of its own: what the shell was left holding
    // for a process its signal stopped is not the program's answer, so the run reports the
    // platform's own value instead ([`PLATFORM_ENDED_EXIT_CODE`]).
    let exit_code = if timed_out {
        PLATFORM_ENDED_EXIT_CODE
    } else {
        session.exit_status().unwrap_or(status)
    };

    // The filesystem as the command left it, back into the session's own: the files it holds
    // and the directories it has, so the next command of the session finds both.
    filesystem.files = session
        .tree_files()
        .into_iter()
        .map(|(path, contents)| (path.to_string(), contents.to_string()))
        .collect();
    filesystem.directories = {
        // What the session KEEPS of them is held to the ceilings above: the paths are
        // caller-written, so they are taken in path order until the count or the total is
        // reached rather than kept whatever they come to.
        let mut kept: BTreeSet<String> = BTreeSet::new();
        let mut bytes = 0usize;
        for path in session.tree_directories() {
            if kept.len() >= MAX_COMMAND_DIRECTORIES {
                break;
            }
            let grown = bytes.saturating_add(path.len());
            if grown > MAX_COMMAND_DIRECTORY_BYTES {
                break;
            }
            bytes = grown;
            kept.insert(path.to_string());
        }
        kept
    };

    RuntimeCommandRun {
        stdout: stream_text(session.output(), session.output_ends_with_newline()),
        stderr: stream_text(session.errors(), session.errors_end_with_newline()),
        exit_code,
        unresolved_program: session.unresolved_program().map(str::to_string),
        timed_out,
        slept: session.slept(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `AgentManagedRuntimeType` the deployment a command is sent to names, which is what
    /// its container is an installation of (source: `smithy_query(query="shape",
    /// shape="AgentManagedRuntimeType")`).
    const PYTHON_RUNTIME: &str = "PYTHON_3_12";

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
    /// commands of one session, its DIRECTORIES as well as its files.
    #[test]
    fn a_command_is_performed_and_its_tree_persists() {
        let environment: BTreeMap<String, String> =
            [("AGENT_STAGE".to_string(), "probe".to_string())]
                .into_iter()
                .collect();
        let mut filesystem = SessionFilesystem::default();

        let wrote = run_runtime_command(
            "/bin/sh -c 'echo \"$AGENT_STAGE\" > stage.txt'",
            PYTHON_RUNTIME,
            &environment,
            &mut filesystem,
            &[],
            allowed_command_time(None),
        );
        assert_eq!(
            (wrote.exit_code, wrote.status()),
            (0, COMMAND_COMPLETED),
            "case \"a redirection of the environment\": got {wrote:?}"
        );
        assert_eq!(
            filesystem
                .files
                .get(&format!("{COMMAND_WORKING_DIRECTORY}/stage.txt"))
                .map(String::as_str),
            Some("probe\n"),
            "case \"a redirection of the environment\": expected the file in the session's \
             filesystem, at the path the working directory resolves it to, got {:?}",
            filesystem.files
        );

        let read = run_runtime_command(
            "cat stage.txt",
            PYTHON_RUNTIME,
            &environment,
            &mut filesystem,
            &[],
            allowed_command_time(None),
        );
        assert_eq!(
            (read.exit_code, read.stdout.as_str()),
            (0, "probe\n"),
            "case \"the next command of the session\": got {read:?}"
        );

        // A DIRECTORY one command of the session made is one the next command of it writes
        // under, by a path that resolves only because the directory is still there.
        let made = run_runtime_command(
            "mkdir /tmp/kept",
            PYTHON_RUNTIME,
            &environment,
            &mut filesystem,
            &[],
            allowed_command_time(None),
        );
        assert_eq!(
            (made.exit_code, made.stderr.as_str()),
            (0, ""),
            "case \"a directory the command made\": got {made:?}"
        );
        let under = run_runtime_command(
            "/bin/sh -c 'printf %s held > /tmp/kept/note.txt'",
            PYTHON_RUNTIME,
            &environment,
            &mut filesystem,
            &[],
            allowed_command_time(None),
        );
        assert_eq!(
            (
                under.exit_code,
                under.stderr.as_str(),
                filesystem.files.get("/tmp/kept/note.txt").map(String::as_str)
            ),
            (0, "", Some("held")),
            "case \"a write under a directory an earlier command made\": got {under:?} with {:?}",
            filesystem.files
        );

        // A command naming nothing the shell provides did not run, and says so the way a
        // shell says it.
        let unresolved = run_runtime_command(
            "definitely-not-a-utility",
            PYTHON_RUNTIME,
            &environment,
            &mut filesystem,
            &[],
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

    /// RULE: the filesystems the DEPLOYMENT configures are mounted at the paths it names, so a
    /// command writes under one of them without making it first — and a path under no mount
    /// and no directory resolves to nothing.
    ///
    /// The rows span the mount paths a deployment can name and the depth a command writes at
    /// under one.
    #[test]
    fn a_configured_filesystem_is_mounted_where_the_deployment_says() {
        let environment = BTreeMap::new();
        let mounts = vec!["/mnt/ws".to_string(), "/mnt/shared/data".to_string()];
        // (case, the command line, whether it succeeds)
        let rows: [(&str, &str, bool); 4] = [
            (
                "a write at a mount's own root",
                "/bin/sh -c 'printf %s held > /mnt/ws/note.txt'",
                true,
            ),
            (
                "a write under a nested mount path",
                "/bin/sh -c 'printf %s held > /mnt/shared/data/note.txt'",
                true,
            ),
            (
                "a directory made under a mount",
                "/bin/sh -c 'mkdir /mnt/ws/work && printf %s held > /mnt/ws/work/note.txt'",
                true,
            ),
            (
                "a write under a path no mount and no command made",
                "/bin/sh -c 'printf %s held > /mnt/absent/note.txt'",
                false,
            ),
        ];
        for (case, line, succeeds) in rows {
            let mut filesystem = SessionFilesystem::default();
            let run = run_runtime_command(
                line,
                PYTHON_RUNTIME,
                &environment,
                &mut filesystem,
                &mounts,
                allowed_command_time(None),
            );
            assert_eq!(
                run.exit_code == 0,
                succeeds,
                "case {case:?}: expected success={succeeds}, got {run:?}"
            );
        }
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
                "/bin/sh -c 'mkdir -p /tmp/work && cd /tmp/work && printf %s held > note.txt'",
                "",
                Some("/tmp/work/note.txt"),
            ),
            (
                "a directory the command made, written under by absolute path",
                "/bin/sh -c 'mkdir -p /tmp/work/deeper && printf %s held > \
                 /tmp/work/deeper/note.txt'",
                "",
                Some("/tmp/work/deeper/note.txt"),
            ),
            (
                "a stream sent to the null device",
                "/bin/sh -c 'echo discarded > /dev/null'",
                "",
                None,
            ),
        ];
        for (case, line, stdout, held) in rows {
            let mut filesystem = SessionFilesystem::default();
            let run = run_runtime_command(
                line,
                PYTHON_RUNTIME,
                &environment,
                &mut filesystem,
                &[],
                allowed_command_time(None),
            );
            assert_eq!(
                (run.exit_code, run.stdout.as_str(), run.stderr.as_str()),
                (0, stdout, ""),
                "case {case:?}: expected a success writing {stdout:?}, got {run:?}"
            );
            let files = &filesystem.files;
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

    /// One row of the table below: a command line, and what performing it produced.
    struct Performed {
        case: &'static str,
        line: &'static str,
        stdout: &'static str,
        stderr: &'static str,
        exit_code: i32,
        unresolved: Option<&'static str>,
    }

    /// RULE: a command that invokes the SHELL explicitly performs the script its `-c` option
    /// carries — the script's standard output and standard error are reported apart and its own
    /// status is the status of the command — and a command naming a program the runtime
    /// provides none of is reported as a program that did not run rather than as one that ran
    /// and failed.
    ///
    /// The rows span what the rule generalises over: whether the line invokes the shell or names
    /// a program directly, which of its two streams the script wrote to, and whether the program
    /// the line named is one the runtime has.
    #[test]
    fn an_explicit_shell_invocation_performs_the_script_it_carries() {
        let environment = BTreeMap::new();
        let rows = [
            Performed {
                case: "a script writing to both streams and ending on its own status",
                line: "/bin/sh -c 'printf out-probe; printf err-probe >&2; exit 7'",
                stdout: "out-probe",
                stderr: "err-probe",
                exit_code: 7,
                unresolved: None,
            },
            Performed {
                case: "a script sequencing two commands",
                line: "/bin/sh -c 'echo first; echo second'",
                stdout: "first\nsecond\n",
                stderr: "",
                exit_code: 0,
                unresolved: None,
            },
            Performed {
                case: "a script asking about a path the deployment does not have",
                line: "/bin/sh -c 'test -x /opt/absent/run'",
                stdout: "",
                stderr: "",
                exit_code: 1,
                unresolved: None,
            },
            Performed {
                case: "a script redirecting a stream into the session's tree",
                line: "/bin/sh -c 'echo kept > /tmp/kept.txt; cat /tmp/kept.txt'",
                stdout: "kept\n",
                stderr: "",
                exit_code: 0,
                unresolved: None,
            },
            Performed {
                case: "a command naming a program the runtime does not have",
                line: "/opt/absent/run",
                stdout: "",
                stderr: "sh: /opt/absent/run: command not found\n",
                exit_code: 127,
                unresolved: Some("/opt/absent/run"),
            },
            Performed {
                case: "a command naming a utility the session provides",
                line: "echo plain",
                stdout: "plain\n",
                stderr: "",
                exit_code: 0,
                unresolved: None,
            },
        ];
        for row in rows {
            let Performed {
                case,
                line,
                stdout,
                stderr,
                exit_code,
                unresolved,
            } = row;
            let mut filesystem = SessionFilesystem::default();
            let run = run_runtime_command(
                line,
                PYTHON_RUNTIME,
                &environment,
                &mut filesystem,
                &[],
                allowed_command_time(Some(60)),
            );
            assert_eq!(
                (
                    run.stdout.as_str(),
                    run.stderr.as_str(),
                    run.exit_code,
                    run.unresolved_program.as_deref(),
                ),
                (stdout, stderr, exit_code, unresolved),
                "case {case:?}: expected {stdout:?} / {stderr:?} / {exit_code} / {unresolved:?}, \
                 got {run:?}"
            );
        }
    }

    /// RULE: a command line of the length the member that carries it publishes is PERFORMED:
    /// what one line may be is that member's own maximum ([`MAX_COMMAND_BYTES`]) rather than a
    /// figure of the session's, so a command inside it runs instead of being reported as a line
    /// the shell could not read.
    ///
    /// The rows span the published bound: one short line, one just inside it and the bound
    /// itself.
    #[test]
    fn a_command_of_the_length_the_member_publishes_is_performed() {
        let environment = BTreeMap::new();
        // (case, how many bytes the command line comes to)
        let rows: [(&str, usize); 3] = [
            ("a short line", 32),
            ("one byte inside the published maximum", MAX_COMMAND_BYTES - 1),
            ("the published maximum itself", MAX_COMMAND_BYTES),
        ];
        for (case, length) in rows {
            let mut filesystem = SessionFilesystem::default();
            let written = "echo ";
            let line = format!("{written}{}", "a".repeat(length - written.len()));
            let run = run_runtime_command(
                &line,
                PYTHON_RUNTIME,
                &environment,
                &mut filesystem,
                &[],
                allowed_command_time(None),
            );
            assert_eq!(
                (run.exit_code, run.unresolved_program.as_deref(), run.stderr.as_str()),
                (0, None, ""),
                "case {case:?}: expected a line of {length} bytes to be performed, got exit {} \
                 with {:?}",
                run.exit_code,
                run.stderr
            );
        }
    }

    /// RULE: a command whose own waits state more time than the invocation allows it is ENDED
    /// where it stands, so its status is `TIMED_OUT` and what it wrote after that point was
    /// never written.
    #[test]
    fn a_command_past_its_allowance_is_ended_and_reports_timed_out() {
        let environment = BTreeMap::new();
        let mut filesystem = SessionFilesystem::default();
        let run = run_runtime_command(
            "/bin/sh -c 'echo before; sleep 30; echo after'",
            PYTHON_RUNTIME,
            &environment,
            &mut filesystem,
            &[],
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

    /// One row of the interpreter table below: a command line, and what performing it in the
    /// container of a runtime deployed on `runtime` produced.
    struct Interpreted {
        case: &'static str,
        runtime: &'static str,
        line: &'static str,
        stdout: &'static str,
        exit_code: i32,
        unresolved: Option<&'static str>,
        /// The file the line's program left in the session's filesystem, and its contents.
        left: Option<(&'static str, &'static str)>,
    }

    /// RULE: a command runs in the CONTAINER the version it was sent to was deployed out of, so
    /// the programs that container provides — the interpreter of the managed runtime it is an
    /// installation of above all — are programs the line resolves and RUNS, and what the
    /// program wrote, the status it ended on and what it left in the session's filesystem are
    /// the program's own.
    ///
    /// The rows span what the rule generalises over: the FORM the line hands the program to the
    /// interpreter in (an inline program, one read on standard input, a file of the session's
    /// own filesystem), whether the program reads the session (its environment, the stage
    /// before it in a pipeline) or writes it, how the program ended, and whether the container
    /// provides the program the line named at all.
    #[test]
    fn a_command_runs_the_programs_its_runtimes_container_provides() {
        let environment: BTreeMap<String, String> =
            [("AGENT_STAGE".to_string(), "probe".to_string())]
                .into_iter()
                .collect();
        let rows = [
            Interpreted {
                case: "an inline program",
                runtime: PYTHON_RUNTIME,
                line: "python3 -c 'print(6 * 7)'",
                stdout: "42\n",
                exit_code: 0,
                unresolved: None,
                left: None,
            },
            Interpreted {
                case: "a program read on standard input",
                runtime: PYTHON_RUNTIME,
                line: "/bin/sh -c 'python3 - <<PROGRAM\nprint(\"read-on-stdin\")\nPROGRAM\n'",
                stdout: "read-on-stdin\n",
                exit_code: 0,
                unresolved: None,
                left: None,
            },
            Interpreted {
                case: "a program held as a file of the session's filesystem",
                runtime: PYTHON_RUNTIME,
                line: "/bin/sh -c \"printf '%s\\n' \\\"print('from-a-file')\\\" > \
                       /tmp/program.py && python3 /tmp/program.py\"",
                stdout: "from-a-file\n",
                exit_code: 0,
                unresolved: None,
                left: Some(("/tmp/program.py", "print('from-a-file')\n")),
            },
            Interpreted {
                case: "a program reading the environment the runtime gives it",
                runtime: PYTHON_RUNTIME,
                line: "python3 -c 'import os; print(os.environ.get(\"AGENT_STAGE\", \"\"))'",
                stdout: "probe\n",
                exit_code: 0,
                unresolved: None,
                left: None,
            },
            Interpreted {
                case: "a program writing a file of the session's filesystem",
                runtime: PYTHON_RUNTIME,
                line: "/bin/sh -c \"python3 -c 'open(\\\"/tmp/mark\\\", \\\"w\\\")\
                       .write(\\\"kept\\\\n\\\")' && cat /tmp/mark\"",
                stdout: "kept\n",
                exit_code: 0,
                unresolved: None,
                left: Some(("/tmp/mark", "kept\n")),
            },
            Interpreted {
                case: "a program reading the stage before it in a pipeline",
                runtime: PYTHON_RUNTIME,
                line: "/bin/sh -c \"echo piped | python3 -c 'import sys; \
                       print(sys.stdin.read().strip())'\"",
                stdout: "piped\n",
                exit_code: 0,
                unresolved: None,
                left: None,
            },
            Interpreted {
                case: "a program that raised",
                runtime: PYTHON_RUNTIME,
                line: "python3 -c 'raise RuntimeError(\"no\")'",
                stdout: "",
                exit_code: 1,
                unresolved: None,
                left: None,
            },
            Interpreted {
                case: "a program the container of this runtime does not provide",
                runtime: "NODE_22",
                line: "python3 -c 'print(1)'",
                stdout: "",
                exit_code: 127,
                unresolved: Some("python3"),
                left: None,
            },
        ];
        for row in rows {
            let Interpreted {
                case,
                runtime,
                line,
                stdout,
                exit_code,
                unresolved,
                left,
            } = row;
            let mut filesystem = SessionFilesystem::default();
            let run = run_runtime_command(
                line,
                runtime,
                &environment,
                &mut filesystem,
                &[],
                allowed_command_time(Some(60)),
            );
            assert_eq!(
                (
                    run.stdout.as_str(),
                    run.exit_code,
                    run.unresolved_program.as_deref()
                ),
                (stdout, exit_code, unresolved),
                "case {case:?}: expected {stdout:?} / {exit_code} / {unresolved:?}, got {run:?}"
            );
            let files = &filesystem.files;
            match left {
                Some((path, contents)) => assert_eq!(
                    files.get(path).map(String::as_str),
                    Some(contents),
                    "case {case:?}: expected {contents:?} at {path:?}, got {files:?}"
                ),
                None => assert!(
                    files.is_empty(),
                    "case {case:?}: expected nothing left in the session's filesystem, got \
                     {files:?}"
                ),
            }
        }
    }

    /// RULE: a command LINE is an argument vector, not shell text: its words name the program
    /// the runtime runs and that program's arguments, so nothing in a word is expanded, split
    /// or globbed and no operator in one sequences a second command — and a word naming one of
    /// the shell's own special built-ins names nothing executable at all, so the line did not
    /// run.
    ///
    /// The rows span what the rule generalises over: what a word carries that a shell would
    /// have read (a parameter, an operator, a pattern, a quote), whether the line names a shell
    /// explicitly, and whether the program it names is executable at all.
    #[test]
    fn a_command_line_is_an_argument_vector_and_not_shell_text() {
        let environment: BTreeMap<String, String> =
            [("AGENT_STAGE".to_string(), "probe".to_string())]
                .into_iter()
                .collect();
        // (case, the command line, what it wrote to standard output, its status)
        let rows: [(&str, &str, &str, i32); 7] = [
            (
                "a word spelling a parameter",
                "echo \"$AGENT_STAGE\"",
                "$AGENT_STAGE\n",
                0,
            ),
            (
                "the same parameter inside an explicit shell's program",
                "/bin/sh -c 'echo \"$AGENT_STAGE\"'",
                "probe\n",
                0,
            ),
            (
                "a word carrying a sequencing operator",
                "echo first ';' echo second",
                "first ; echo second\n",
                0,
            ),
            (
                "a word carrying a redirection operator",
                "echo kept '>' /tmp/never.txt",
                "kept > /tmp/never.txt\n",
                0,
            ),
            (
                "a word carrying a pathname pattern",
                "echo '*'",
                "*\n",
                0,
            ),
            (
                // One character, and one of the shell's own special built-ins: nothing of the
                // runtime is executable under that name.
                "a word naming a shell special built-in",
                ":",
                "",
                EXEC_FAILED_EXIT_CODE,
            ),
            (
                "another special built-in, with operands after it",
                "export FOO=bar",
                "",
                EXEC_FAILED_EXIT_CODE,
            ),
        ];
        for (case, line, stdout, exit_code) in rows {
            let mut filesystem = SessionFilesystem::default();
            let run = run_runtime_command(
                line,
                PYTHON_RUNTIME,
                &environment,
                &mut filesystem,
                &[],
                allowed_command_time(Some(60)),
            );
            assert_eq!(
                (run.stdout.as_str(), run.exit_code),
                (stdout, exit_code),
                "case {case:?}: expected {stdout:?} and exit {exit_code}, got {run:?}"
            );
            assert_eq!(
                run.unresolved_program, None,
                "case {case:?}: the line named something the runtime understands, got {run:?}"
            );
            assert!(
                filesystem.files.is_empty(),
                "case {case:?}: no operator of a word reached the filesystem, got {:?}",
                filesystem.files
            );
            // A line that did not run says so on standard error rather than silently.
            assert_eq!(
                !run.stderr.is_empty(),
                exit_code == EXEC_FAILED_EXIT_CODE,
                "case {case:?}: expected a diagnostic exactly for a line that did not run, got \
                 {run:?}"
            );
        }
    }

    /// RULE: what a command wrote is carried WHOLE, however many bytes it comes to and whatever
    /// lines it arrives in — up to what one answer may carry ([`MAX_RESPONSE_BYTES`]), past
    /// which the run is reported by its own total instead.
    ///
    /// The rows span the sizes the rule generalises over: a short block, a block far past what
    /// one line of a log would carry, and one past the device-block size a read of a character
    /// device would otherwise have stopped at.
    #[test]
    fn a_commands_whole_output_is_carried_however_many_bytes_it_comes_to() {
        let environment = BTreeMap::new();
        // (case, how many bytes the command writes)
        let rows: [(&str, usize); 3] = [
            ("a short block", 1_024),
            ("a block past the longest line a log carries", 512 * 1024),
            ("a block past one device read", 1_000_000),
        ];
        for (case, bytes) in rows {
            let mut filesystem = SessionFilesystem::default();
            let run = run_runtime_command(
                &format!("/bin/sh -c 'head -c {bytes} /dev/zero | tr \"\\0\" a'"),
                PYTHON_RUNTIME,
                &environment,
                &mut filesystem,
                &[],
                allowed_command_time(Some(600)),
            );
            assert_eq!(
                (run.stdout.len(), run.exit_code, run.stderr.as_str()),
                (bytes, 0, ""),
                "case {case:?}: expected {bytes} bytes and a success, got {} bytes / exit {} / \
                 {:?}",
                run.stdout.len(),
                run.exit_code,
                run.stderr
            );
            assert!(
                run.stdout.bytes().all(|byte| byte == b'a'),
                "case {case:?}: expected the bytes the command wrote"
            );
            assert!(
                !run.past_the_response_cap(),
                "case {case:?}: a block inside the cap is answered rather than refused"
            );
        }
    }

    /// RULE: a run whose two streams come to more than one answer may carry is past the cap,
    /// and the sentence it is refused with states the total the run came to beside the
    /// published maximum.
    ///
    /// The rows span the bound: well inside it, the published maximum itself, one byte past it
    /// and the two streams TOGETHER passing it while neither does alone. Each row's streams are
    /// built at their real lengths, so what is asserted is the run's own reading of them.
    #[test]
    fn a_run_past_the_response_cap_is_reported_by_its_own_total() {
        // (case, the bytes on standard output, the bytes on standard error, past the cap)
        let rows: [(&str, usize, usize, bool); 5] = [
            ("well inside the cap", 1_024, 0, false),
            ("the published maximum itself", MAX_RESPONSE_BYTES, 0, false),
            ("one byte past the maximum", MAX_RESPONSE_BYTES + 1, 0, true),
            (
                "the maximum, with one byte on the other stream",
                MAX_RESPONSE_BYTES,
                1,
                true,
            ),
            (
                "neither stream past it alone, together one byte past it",
                MAX_RESPONSE_BYTES / 2 + 1,
                MAX_RESPONSE_BYTES / 2,
                true,
            ),
        ];
        for (case, stdout, stderr, past) in rows {
            let run = RuntimeCommandRun {
                stdout: "a".repeat(stdout),
                stderr: "e".repeat(stderr),
                exit_code: 0,
                unresolved_program: None,
                timed_out: false,
                slept: Duration::ZERO,
            };
            let total = stdout.saturating_add(stderr);
            assert_eq!(
                run.response_bytes(),
                total,
                "case {case:?}: the total an answer would carry is both streams together"
            );
            assert_eq!(
                run.past_the_response_cap(),
                past,
                "case {case:?}: expected past={past} for a total of {total}"
            );
            assert_eq!(
                response_past_the_cap_message(run.response_bytes()),
                format!(
                    "Total response size of {total} bytes exceeds the maximum allowed size of \
                     104857600 bytes"
                ),
                "case {case:?}: got {:?}",
                response_past_the_cap_message(run.response_bytes())
            );
        }
    }

    /// RULE: the session's storage holds no name longer than the filesystem's own `NAME_MAX`,
    /// counted in BYTES: a command creating one is refused by the mount with the
    /// `ENAMETOOLONG` diagnostic the utility words for it, a non-zero status, and nothing
    /// created — while a name inside the bound is created.
    ///
    /// The rows span the unit the length is counted in and both sides of the bound (source:
    /// `crate::state` mounts the session's storage over the shared tree, whose bound is
    /// `service_common::posix_shell_volume::MAX_NAME_BYTES`).
    #[test]
    fn session_storage_holds_no_name_past_the_byte_limit() {
        let environment = BTreeMap::new();
        let mounts = vec![COMMAND_WORKING_DIRECTORY.to_string()];
        // (case, the name, whether the directory is created)
        let rows: [(&str, String, bool); 4] = [
            ("255 ASCII bytes", "a".repeat(255), true),
            ("256 ASCII bytes", "a".repeat(256), false),
            (
                // 127 two-byte characters and one ASCII character: 255 bytes, 128 characters.
                "255 bytes as two-byte characters",
                format!("{}z", "\u{e9}".repeat(127)),
                true,
            ),
            (
                // 128 two-byte characters: 256 bytes.
                "256 bytes as two-byte characters",
                "\u{e9}".repeat(128),
                false,
            ),
        ];
        for (case, name, created) in rows {
            let mut filesystem = SessionFilesystem::default();
            let path = format!("{COMMAND_WORKING_DIRECTORY}/{name}");
            let run = run_runtime_command(
                &format!("mkdir {path}"),
                PYTHON_RUNTIME,
                &environment,
                &mut filesystem,
                &mounts,
                allowed_command_time(Some(30)),
            );
            assert_eq!(
                run.exit_code == 0,
                created,
                "case {case:?}: expected created={created} for a name of {} bytes, got {run:?}",
                name.len()
            );
            assert_eq!(
                run.status(),
                COMMAND_COMPLETED,
                "case {case:?}: the command reached its own end either way, got {run:?}"
            );
            if created {
                assert_eq!(
                    (run.stdout.as_str(), run.stderr.as_str()),
                    ("", ""),
                    "case {case:?}: a created directory is made quietly, got {run:?}"
                );
                assert!(
                    filesystem.directories.contains(&path),
                    "case {case:?}: expected the directory in the session's filesystem, got {:?}",
                    filesystem.directories
                );
            } else {
                assert_eq!(
                    run.stderr,
                    format!("mkdir: cannot create directory '{path}': File name too long\n"),
                    "case {case:?}: expected the mount's own diagnostic, got {:?}",
                    run.stderr
                );
                assert!(
                    !filesystem.directories.contains(&path),
                    "case {case:?}: expected nothing created, got {:?}",
                    filesystem.directories
                );
            }
        }
    }

    /// RULE: a filesystem the deployment MOUNTS into the runtime holds directories nested at
    /// most [`MAX_MOUNTED_DIRECTORY_LEVELS`] levels below its own mount point, and the create
    /// of one below that is refused by the mount for want of ROOM — the standard diagnostic
    /// `mkdir` words for `ENOSPC`, a non-zero status and a stream that still closes
    /// COMPLETED — while the levels at and above the bound stay there to be read; the
    /// session's own storage ([`COMMAND_WORKING_DIRECTORY`]) is no such filesystem and nests
    /// as deeply as its paths allow.
    ///
    /// The rows span both sides of the bound — one level under it, exactly at it, the first
    /// level past it and one further past it — and the same nesting under the session's own
    /// storage, which the mount's bound does not reach.
    #[test]
    fn a_mounted_filesystem_holds_the_nesting_of_its_mount_and_no_more() {
        /// `path` with `levels` directories named `n` nested under it, which is the deepest
        /// path of a chain that many levels deep.
        fn nested(path: &str, levels: usize) -> String {
            let mut built = path.to_string();
            for _ in 0..levels {
                built.push_str("/n");
            }
            built
        }

        let environment = BTreeMap::new();
        let mount = "/mnt/ws";
        let mounts = vec![mount.to_string()];
        let levels = MAX_MOUNTED_DIRECTORY_LEVELS;
        // (case, the directory the chain hangs under, how many levels down, the utility the
        // deepest level is made with, room for it)
        let rows: [(&str, &str, usize, &str, bool); 5] = [
            (
                "one level under the mount's bound",
                mount,
                levels - 1,
                "mkdir",
                true,
            ),
            (
                "exactly the levels the mount holds",
                mount,
                levels,
                "mkdir",
                true,
            ),
            (
                "the first level past the bound",
                mount,
                levels + 1,
                "mkdir",
                false,
            ),
            (
                "further past the bound, with every level in between asked for",
                mount,
                levels + 4,
                "mkdir -p",
                false,
            ),
            (
                "the same nesting under the session's own storage",
                COMMAND_WORKING_DIRECTORY,
                levels + 1,
                "mkdir",
                true,
            ),
        ];
        for (case, under, depth, utility, room) in rows {
            let mut filesystem = SessionFilesystem::default();
            let path = nested(under, depth);
            // The levels above the one being made, as deep as the filesystem holds them — so
            // what a deeper create is refused for is the nesting below them rather than a
            // parent nothing made.
            let already = depth.saturating_sub(1).min(levels);
            let held = nested(under, already);
            let made = run_runtime_command(
                &format!("mkdir -p {held}"),
                PYTHON_RUNTIME,
                &environment,
                &mut filesystem,
                &mounts,
                allowed_command_time(Some(30)),
            );
            assert_eq!(
                (made.exit_code, made.stderr.as_str()),
                (0, ""),
                "case {case:?}: expected the {already} levels above to be made, got {made:?}"
            );

            let run = run_runtime_command(
                &format!("{utility} {path}"),
                PYTHON_RUNTIME,
                &environment,
                &mut filesystem,
                &mounts,
                allowed_command_time(Some(30)),
            );
            assert_eq!(
                run.status(),
                COMMAND_COMPLETED,
                "case {case:?}: the command reached its own end either way, got {run:?}"
            );
            if room {
                assert_eq!(
                    (run.exit_code, run.stdout.as_str(), run.stderr.as_str()),
                    (0, "", ""),
                    "case {case:?}: expected {path:?} to be created quietly, got {run:?}"
                );
                assert!(
                    filesystem.directories.contains(&path),
                    "case {case:?}: expected {path:?} in the session's filesystem"
                );
                continue;
            }
            assert_ne!(
                run.exit_code, 0,
                "case {case:?}: expected a non-zero status for {path:?}, got {run:?}"
            );
            assert_eq!(
                run.stderr,
                format!("mkdir: cannot create directory '{path}': No space left on device\n"),
                "case {case:?}: expected the mount's own out-of-room diagnostic, got {run:?}"
            );
            assert!(
                !filesystem.directories.contains(&path),
                "case {case:?}: expected nothing created at {path:?}"
            );
            // What the mount DOES hold is still there for the next command of the session to
            // read: a create it had no room for took nothing away.
            let readable = run_runtime_command(
                &format!("/bin/sh -c 'test -d {held} && test ! -e {path}'"),
                PYTHON_RUNTIME,
                &environment,
                &mut filesystem,
                &mounts,
                allowed_command_time(Some(30)),
            );
            assert_eq!(
                readable.exit_code, 0,
                "case {case:?}: expected the {already} levels to stay readable and {path:?} to \
                 be absent, got {readable:?}"
            );
        }
    }
}
