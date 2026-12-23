// SPDX-License-Identifier: CC0-1.0

//! The PYTHON PROGRAM a container's command runs: the guest script an image whose program is a
//! language runtime is given, performed over that container's own filesystem, environment and
//! network.
//!
//! # The rule this module implements
//!
//! `ContainerDefinition$command` is "the command that's passed to the container" and
//! `entryPoint` the "entry point that's passed to the container": together the argument vector
//! the container's image runs. A container whose image IS a language runtime — the AWS Lambda
//! base images, the `python` images, every framework image built on one — is given its work as
//! that runtime's own invocation over a program: `python3 -c <source>`, `python3 <script>`,
//! `python3 -m <module>`, or the program the interpreter reads on standard input (`python3 -`).
//! So the behaviour of such a container IS what that program does: what it prints is what the
//! container wrote — "the `awslogs` log driver sends container logs to Amazon CloudWatch Logs" —
//! and the status it exits with is `Container$exitCode`, "the exit code returned from the
//! container".
//!
//! That is what happens here: the program is EXECUTED, and nothing about the container is
//! claimed that running it did not produce.
//!
//! # The engine is NOT this module's
//!
//! No execution substrate is introduced. The interpreter is the one contained Python engine this
//! workspace embeds
//! ([`::service_com_amazonaws_lambda_awsgirapiservice::state::execution::python`]), the same
//! engine a Systems Manager command's inline program
//! (`…ssm…::state::guest_python`), a SageMaker job's container program
//! (`…sagemaker…::state::container_python`) and an `aws:executeScript` step run their Python in.
//! Everything that CONTAINS and BOUNDS a run therefore lives in that one engine and is
//! maintained once: its native modules are an allow-list with no subprocess, memory-map,
//! native-library or thread module in it, its operating-system module is that crate's own with
//! every host-reaching call refused, every way of opening a file of the HOST is taken away
//! before a line of guest code runs, and the deadline, traced-step, memory, recursion and
//! answer bounds are enforced in host code the program cannot reach.
//!
//! What this module adds is the CONTAINER, and nothing else:
//!
//! * the INVOCATION read off the container's own argument vector ([`GuestPythonProgram`]) — the
//!   four forms a vector carries a program in;
//! * the ENVIRONMENT it runs with, which is the container's own variables (its definition's
//!   `environment`, a `RunTask` override of it, the values fetched for its `secrets` and the
//!   addresses Amazon ECS puts there) — handed to the engine so the HOST installs them before a
//!   line of the program is read, which is where `os.environ` answers from;
//! * the FILESYSTEM it reads and writes, which is the CONTAINER's own
//!   ([`super::container_filesystem`]): its writable layer and the volumes its `mountPoints`
//!   mount. The files it holds are put in the run's own tree before the program starts and what
//!   the program LEFT is written back through the container's own filesystem afterwards, so a
//!   file an earlier command of the same container wrote is the file the program opens, and a
//!   file the program wrote is the one a later reader of that container finds;
//! * the two CONSOLE streams, delivered AS THE PROGRAM WRITES THEM
//!   ([`::service_com_amazonaws_lambda_awsgirapiservice::state::execution::python::GuestConsole`]):
//!   a container's program is a PROCESS, so the lines it writes are in its log stream while it
//!   is still running — which is the whole of what a client watching a long-lived container
//!   observes — rather than only once it has ended;
//! * the SEAM its own AWS SDK calls are made through, which is the TASK's: the session of its
//!   task role ([`super::task_role_credentials`]), so a call a container's program makes is
//!   judged on the policies in force on that role exactly as the same call made from its shell
//!   through the CLI is ([`super::container_aws_cli`]), and a task holding no credential makes
//!   no call at all;
//! * the PROGRAMS a child of it resolves against ([`ContainerPrograms`]), which are the
//!   container's own: `subprocess.run(["curl", …])` in a container's program reaches the very
//!   HTTP client the line `curl …` of a shell program of that container reaches
//!   ([`super::container_http_client`]) — so a request such a program makes is answered by the
//!   server published at the address it named ([`::service_common::served_http_addresses`]) and
//!   is decided by the security groups on the destination's own interface
//!   ([`super::task_reachability`]), which is the one control over who reaches a task.
//!
//! # A program nothing performed CLAIMS NOTHING
//!
//! A vector naming the interpreter with no program for it, a run this process could not carry
//! out at all, and a run one of this emulator's own bounds stopped each report NO status: the
//! container never exited, so no `exitCode` and no stop is claimed for it
//! ([`super::ContainerOutcome::Abandoned`]) — while the lines such a run had already written
//! stay delivered, because the container really wrote them. Only a program that ran to its own
//! end reports the status it exited with.
//!
//! # Bounds
//!
//! Every bound is this emulator's, in host code the program cannot reach: how many guest
//! programs this process runs at once ([`MAX_CONCURRENT_GUEST_PROGRAMS`]), how much of THIS
//! host's own time one of them may take ([`GUEST_HOST_CEILING`], clamped besides to what is left
//! of the container run's own lifetime), how many traced events it may execute
//! ([`MAX_GUEST_STEPS`]), how much memory and scratch storage it may hold, how deep it may
//! recurse, and how large the answer it leaves may be. The run's own clock is DRIVEN by the run
//! ([`GUEST_CLOCK_TICK`]) so a program that computes without end is answered by its step budget
//! rather than by how fast this host happens to be, and its waits really pass, because a client
//! watching such a container observes it while it is still in flight.

use ::std::collections::BTreeMap;
use ::std::sync::atomic::{AtomicUsize, Ordering};
use ::std::sync::Arc;
use ::std::time::{Duration, Instant};

use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::aws_api::Refusal;
use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::guest_http::Answered;
use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::package::PackageModule;
use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::python;
use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::{
    AwsAccess, Budget, Clock, Completion, Stop, RUN_STACK_BYTES,
};
use ::service_common::posix_shell_session::{
    EnvironmentPrograms, ProgramFiles, ProgramInvocation, ProgramOutcome, ProgramStreams,
};

use super::container_http_client::{ContainerHttpClient, HeadersTo, RequestOutcome};

/// The module the kernel is handed to the interpreter as, and the function in it the run
/// resolves.
const KERNEL_MODULE: &str = "ecs_container_program";
/// See [`KERNEL_MODULE`].
const KERNEL_HANDLER: &str = "ecs_container_program.main";

/// The option whose operand IS the program: `python -c <command>`, "execute the Python code in
/// command" (the interpreter's own usage).
const COMMAND_OPTION: &str = "-c";

/// The option that names the MODULE to run: `python -m <module-name>`, "search `sys.path` for the
/// named module and execute its contents as the `__main__` module".
const MODULE_OPTION: &str = "-m";

/// The operand that names STANDARD INPUT as the program: `python -`, "read commands from standard
/// input" — the form a script hands an interpreter a here-document with.
const STANDARD_INPUT_OPERAND: &str = "-";

/// The name `sys.argv[0]` carries for a program the command line itself holds, which is what the
/// interpreter puts there for [`COMMAND_OPTION`].
const COMMAND_ARGV0: &str = "-c";

/// The name `sys.argv[0]` carries for a program read on standard input, which is what the
/// interpreter puts there for [`STANDARD_INPUT_OPERAND`].
const STANDARD_INPUT_ARGV0: &str = "-";

/// The INTERPRETER's own options that leave it RUNNING what it was asked to run, so they may
/// stand in front of the program: `python [-bBdEhiIOqsSuvVWx?] [-c cmd | -m mod | file | -]
/// [args]` (the interpreter's own usage), less the two that print and EXIT — `-h` writes the
/// usage and `-V` the version, so a vector carrying one runs no program at all.
///
/// None of the ones left decides WHICH program runs: `-u` only leaves the streams unbuffered,
/// which is what a container whose output is read as it is written is started with.
const INTERPRETER_FLAGS: &[char] = &[
    'b', 'B', 'd', 'i', 'I', 'E', 'O', 'q', 's', 'S', 'u', 'v', 'x',
];

/// The interpreter's own options that carry a VALUE, which stands in the next word or joined to
/// the option: a warning filter (`-W`) and an implementation-specific option (`-X`).
const INTERPRETER_VALUED_FLAGS: &[char] = &['W', 'X'];

/// How many guest programs this process runs AT ONCE.
///
/// THIS NUMBER IS THE EMULATOR'S: each run stands an interpreter up and holds a thread of this
/// process for as long as the container's program lasts, so without it the memory and CPU one
/// run may take would be multiplied by however many such containers a caller places. A container
/// that finds no interpreter free runs NOTHING and claims nothing.
pub const MAX_CONCURRENT_GUEST_PROGRAMS: usize = 4;

/// How much of THIS HOST's own time ONE guest program may take, past which the engine stops it
/// whatever the program's own clock reads.
///
/// THIS NUMBER IS THE EMULATOR'S, not a span AWS states: a container's program may legitimately
/// run until it is stopped, and this is the wall clock after which this emulator gives up on one
/// instead of holding a thread of itself for the life of the process — the same bound the session
/// that performs a shell program is held to ([`super::container_runtime::CONTAINER_RUN_LIFETIME`]
/// clamps it besides), one order smaller because a run holds a whole interpreter. A run stopped
/// here produced no exit status, so nothing is claimed about its container.
pub const GUEST_HOST_CEILING: Duration = Duration::from_secs(300);

/// How long the engine's own stop is given to land once that ceiling has latched it, and the
/// whole wait the session gives the thread one run happens on. A thread that has still not
/// answered by then is a run this emulator gave up on.
const GUEST_STOP_GRACE: Duration = Duration::from_secs(5);

/// The span of the RUN's OWN clock one program is given.
///
/// The clock is DRIVEN by the run rather than by this host ([`GUEST_CLOCK_TICK`]), so this is a
/// span of the program's own doings and its own waits: it is the lifetime one container's program
/// may have ([`super::container_runtime::CONTAINER_RUN_LIFETIME`]), so a program written to wait
/// for an hour is not ended early by a span of this emulator's choosing — what bounds the HOST is
/// [`GUEST_HOST_CEILING`] beside it.
const GUEST_RUN_CEILING: Duration = super::container_runtime::CONTAINER_RUN_LIFETIME;

/// How far ONE reading of a run's clock moves it.
///
/// Sized so the whole step budget ([`MAX_GUEST_STEPS`]) spends a tiny share of
/// [`GUEST_RUN_CEILING`], which is what leaves a program that computes without end to be answered
/// by a count of its OWN work rather than by a clock.
const GUEST_CLOCK_TICK: Duration = Duration::from_nanos(100);

/// How many traced events one guest program may execute. THIS NUMBER IS THE EMULATOR'S: large
/// enough for a guest script and for the frozen standard library's own import chain, which spends
/// a large share of it before the program's first line, and a count of the program's own work, so
/// it is the same count on every host.
const MAX_GUEST_STEPS: u64 = 20_000_000;

/// How much memory one guest program may add to this process. THIS NUMBER IS THE EMULATOR'S, for
/// the same reason.
const MAX_GUEST_MEMORY_BYTES: u64 = 256 * 1024 * 1024;

/// How much one guest program may write to the filesystem of the run it happens in. THIS NUMBER
/// IS THE EMULATOR'S: that tree is the container's own layer, held in this process's memory.
const MAX_GUEST_SCRATCH_BYTES: u64 = 64 * 1024 * 1024;

/// How much of what the program wrote the ENGINE's own log keeps. The console is delivered as the
/// program writes it ([`GuestConsoleLines`]), so this holds only what the run reports beside it.
const MAX_GUEST_LOG_BYTES: usize = 64 * 1024;

/// How large the value one run may answer with: the status the program exited with and the files
/// it left in the container's filesystem, encoded. A run whose answer is larger is stopped by the
/// engine on this bound and claims no status at all.
const MAX_GUEST_ANSWER_BYTES: usize = 8 * 1024 * 1024;

/// How deep one guest program may recurse. The interpreter's own default is below what the frozen
/// standard library's import chain needs, so this is the limit a run is given; the call that would
/// raise it is taken away by the engine before any guest code runs.
const MAX_GUEST_RECURSION: usize = 2_000;

/// How many files of the container's filesystem one run may write back, and how large one of them
/// may be. THIS NUMBER IS THE EMULATOR'S: what crosses back is bytes a program wrote, so the
/// crossing is bounded here beside what the filesystem itself will hold
/// ([`super::container_filesystem::CONTAINER_LAYER_LIMITS`]).
const MAX_GUEST_WRITTEN_FILES: usize = 256;
/// See [`MAX_GUEST_WRITTEN_FILES`].
const MAX_GUEST_WRITTEN_FILE_BYTES: usize = 256 * 1024;

/// How deep the walk that collects what a program LEFT goes, and how many files it collects:
/// the same bounds the walk that collects what a server SERVES is held to
/// ([`super::container_servers`]), because it is the same tree.
const MAX_GUEST_WALK_DEPTH: usize = 8;

/// The status a program that never ran reports INSIDE the session — the status a shell answers
/// for a command it could not run is the session's own
/// ([`super::container_shell`]), so what is reported here is only what the engine answered.
const GUEST_FAILURE_STATUS: i32 = 1;

/// The status a program that ran to its end with nothing to report exits with.
const EXIT_SUCCESS_STATUS: i32 = 0;

/// The PROGRAM an interpreter's argument vector names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestPythonProgram {
    /// `python3 -c <source> [arguments]`: the program is the source itself.
    Command {
        /// The source the option carries.
        source: String,
        /// The words after it, which are the program's `sys.argv[1..]`.
        arguments: Vec<String>,
    },
    /// `python3 <script> [arguments]`: the program is the file that path names, read out of the
    /// container's own filesystem.
    Script {
        /// The path the vector named.
        path: String,
        /// The words after it.
        arguments: Vec<String>,
    },
    /// `python3 -m <module> [arguments]`: the program is the module the interpreter resolves on
    /// `sys.path`, which for a container is a module of its own filesystem.
    Module {
        /// The module name.
        module: String,
        /// The words after it.
        arguments: Vec<String>,
    },
    /// `python3 - [arguments]`: the program is what the interpreter reads on STANDARD INPUT,
    /// which is what a here-document or a pipeline stage before it carries.
    StandardInput {
        /// The words after the operand.
        arguments: Vec<String>,
    },
}

impl GuestPythonProgram {
    /// What `sys.argv[0]` carries for this form: the path for a script, the module's own name for
    /// a module (which is what `runpy` puts there), and the interpreter's own spelling for the
    /// two that carry the program on the command line.
    fn argv0(&self) -> &str {
        match self {
            Self::Command { .. } => COMMAND_ARGV0,
            Self::Script { path, .. } => path,
            Self::Module { module, .. } => module,
            Self::StandardInput { .. } => STANDARD_INPUT_ARGV0,
        }
    }

    /// The words after the program, which are its positional arguments.
    fn arguments(&self) -> &[String] {
        match self {
            Self::Command { arguments, .. }
            | Self::Script { arguments, .. }
            | Self::Module { arguments, .. }
            | Self::StandardInput { arguments } => arguments,
        }
    }

    /// Whether this form reads the program on STANDARD INPUT, which is the one form whose text
    /// the session has to hand over.
    #[must_use]
    pub fn reads_standard_input(&self) -> bool {
        matches!(self, Self::StandardInput { .. })
    }

    /// The whole invocation as the event states it.
    fn stated(&self, interpreter: &str, standard_input: Option<&str>) -> ::serde_json::Value {
        let mut argv = vec![self.argv0().to_string()];
        argv.extend(self.arguments().iter().cloned());
        let (source, module, file) = match self {
            Self::Command { source, .. } => (Some(source.clone()), None, None),
            Self::Script { path, .. } => (None, None, Some(path.clone())),
            Self::Module { module, .. } => (None, Some(module.clone()), None),
            Self::StandardInput { .. } => (
                Some(standard_input.unwrap_or_default().to_string()),
                None,
                None,
            ),
        };
        ::serde_json::json!({
            "interpreter": interpreter,
            "source": source,
            "module": module,
            "file": file,
            "argv": argv,
            // What the command reads on standard input is the program's own `sys.stdin`, which
            // is what `… | python3 <script>` hands it. For the form whose PROGRAM is that
            // stream, the text is the program and the program reads an empty stream, exactly as
            // the interpreter leaves it.
            "stdin": match self {
                Self::StandardInput { .. } => String::new(),
                _ => standard_input.unwrap_or_default().to_string(),
            },
        })
    }
}

/// Whether `name` names the PYTHON INTERPRETER, as a container's vector names a program: by the
/// name `PATH` resolution would find it under, or by a path whose final component is that name.
///
/// The names are the ones a Python 3 environment provides — `python3`, the version-qualified
/// `python3.<minor>` a release installs beside it, and the `python` the language runtime images
/// resolve to Python 3. `python2` names an interpreter this emulator has none of, so a vector
/// naming it names a program nothing performs.
#[must_use]
pub fn interpreter_named(name: &str) -> bool {
    let name = name.rsplit('/').next().unwrap_or(name);
    if name == "python" || name == "python3" {
        return true;
    }
    name.strip_prefix("python3.").is_some_and(|minor| {
        !minor.is_empty() && minor.chars().all(|digit| digit.is_ascii_digit())
    })
}

/// The program the interpreter invocation `arguments` names — the words AFTER the interpreter —
/// and `None` for an invocation that names none at all: the interactive interpreter, which a
/// container's program cannot be, and one carrying an option that prints and exits.
///
/// The words in front of the program are the interpreter's own options ([`INTERPRETER_FLAGS`],
/// [`INTERPRETER_VALUED_FLAGS`]), which are read and passed over, so `-u -c <source>` runs what
/// `-c <source>` runs.
#[must_use]
pub fn guest_python_program(arguments: &[String]) -> Option<GuestPythonProgram> {
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        if word == COMMAND_OPTION {
            return Some(GuestPythonProgram::Command {
                source: words.next()?.clone(),
                arguments: words.cloned().collect(),
            });
        }
        if word == MODULE_OPTION {
            return Some(GuestPythonProgram::Module {
                module: words.next()?.clone(),
                arguments: words.cloned().collect(),
            });
        }
        if word == STANDARD_INPUT_OPERAND {
            return Some(GuestPythonProgram::StandardInput {
                arguments: words.cloned().collect(),
            });
        }
        if let Some(flags) = word.strip_prefix('-').filter(|rest| !rest.is_empty()) {
            let mut letters = flags.chars();
            while let Some(letter) = letters.next() {
                if INTERPRETER_FLAGS.contains(&letter) {
                    continue;
                }
                if !INTERPRETER_VALUED_FLAGS.contains(&letter) {
                    // An option this reading does not know — `-h` and `-V` among them, which
                    // print and exit — names no program to run.
                    return None;
                }
                // Such an option's value takes the rest of the word where there is one and the
                // next word otherwise, and the word is over either way.
                if letters.as_str().is_empty() {
                    words.next()?;
                }
                break;
            }
            continue;
        }
        return Some(GuestPythonProgram::Script {
            path: word.clone(),
            arguments: words.cloned().collect(),
        });
    }
    None
}

/// Where the two console streams of a guest program are delivered AS IT WRITES THEM.
///
/// Implemented by the session performing the container's program, which puts each write through
/// the very streams every other command of that container writes to — so the lines of a program
/// still running are in its log stream, and a redirection the command carried applies to them.
pub trait GuestConsoleLines: Send + Sync + 'static {
    /// One write the program made: `errors` for its standard error, and standard output
    /// otherwise. The text is the write as the program made it, so framing it into lines is the
    /// caller's.
    fn wrote(&self, errors: bool, text: &str);
}

/// The console of one run, as the ENGINE hands writes over.
struct GuestConsole(Arc<dyn GuestConsoleLines>);

impl python::GuestConsole for GuestConsole {
    fn wrote(&self, errors: bool, text: &str) {
        self.0.wrote(errors, text);
    }
}

/// How many interpreters this process is running right now ([`MAX_CONCURRENT_GUEST_PROGRAMS`]).
static RUNNING_GUEST_PROGRAMS: AtomicUsize = AtomicUsize::new(0);

/// One of this process's interpreter places, held for as long as the run lasts.
struct GuestPlace;

impl GuestPlace {
    /// Take a place, or `None` when this process is already running as many guest programs as it
    /// may — in which case nothing of the program runs.
    fn taken() -> Option<Self> {
        let mut running = RUNNING_GUEST_PROGRAMS.load(Ordering::Relaxed);
        loop {
            if running >= MAX_CONCURRENT_GUEST_PROGRAMS {
                return None;
            }
            match RUNNING_GUEST_PROGRAMS.compare_exchange_weak(
                running,
                running + 1,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Some(Self),
                Err(held) => running = held,
            }
        }
    }

    /// Take a place, WAITING up to `wait` for one to come free.
    ///
    /// Which run waits how long is what something is waiting FOR. A container's own program is
    /// STARTED by the agent, which starts it as soon as this process can run it: a container
    /// whose start found every interpreter busy is a container that starts a moment later, not
    /// one that runs nothing ([`GUEST_PLACE_WAIT`]). A run ANSWERING a request has a client
    /// holding a connection open for the answer, so it waits far less — but it does WAIT
    /// ([`SERVED_PLACE_WAIT`]): the container's server is listening whatever else this process
    /// is running, so a request that arrived while every interpreter was busy is a request
    /// answered a moment later rather than one answered as though nothing were there.
    ///
    /// Called on the blocking thread the run itself happens on, never on an asynchronous
    /// worker.
    fn taken_within(wait: Duration) -> Option<Self> {
        let until = Instant::now() + wait;
        loop {
            if let Some(place) = Self::taken() {
                return Some(place);
            }
            if Instant::now() >= until {
                return None;
            }
            ::std::thread::sleep(GUEST_PLACE_POLL.min(wait));
        }
    }
}

/// How long a run of a container's own PROGRAM waits for one of this process's interpreter
/// places, and how often it looks again while it does.
///
/// THESE NUMBERS ARE THE EMULATOR'S: the places are this process's own
/// ([`MAX_CONCURRENT_GUEST_PROGRAMS`]), so what a start waits for is this emulator's own
/// capacity rather than anything AWS states. It is well under the lifetime a container's run
/// has ([`GUEST_HOST_CEILING`] clamps it besides), so a start that waits this long and still
/// finds none claims nothing about its container.
const GUEST_PLACE_WAIT: Duration = Duration::from_secs(60);
const GUEST_PLACE_POLL: Duration = Duration::from_millis(25);

/// How long a run ANSWERING a request to a server one of these programs is listening with waits
/// for such a place.
///
/// THIS NUMBER IS THE EMULATOR'S, for the same reason: the places are this process's own. It is
/// far shorter than a start's, because a client is holding a connection open for the answer — but
/// it is not nothing: the container's server is listening whether or not this process has an
/// interpreter free at that instant, so a request that arrives while they are all busy is
/// answered once one comes free rather than reported as a request nothing was listening for.
/// Well under the host time one such run may take ([`GUEST_HOST_CEILING`], which the caller
/// clamps besides), so a request that waits this long and still finds no place claims nothing.
const SERVED_PLACE_WAIT: Duration = Duration::from_secs(10);

impl Drop for GuestPlace {
    fn drop(&mut self) {
        RUNNING_GUEST_PROGRAMS.fetch_sub(1, Ordering::AcqRel);
    }
}

/// What a container's guest program is run WITH: the seams it reaches the rest of this emulator
/// through, built per container run beside the session performing it.
#[derive(Debug, Clone, Default)]
pub struct ContainerGuestPython {
    /// How the program's own AWS SDK calls are made: the session of the task's own task role
    /// ([`super::task_role_credentials`]). `None` for a container this emulator can sign no call
    /// for, whose programs then report every call as one that was not made.
    aws: Option<AwsAccess>,
    /// The PROGRAMS of the container a child of this program resolves against
    /// ([`ContainerPrograms`]) — `None` for a session whose container provides none, whose
    /// programs then start no child at all.
    programs: Option<Arc<dyn EnvironmentPrograms>>,
    /// The NETWORK the requests such a program sends ITSELF travel on
    /// ([`ContainerNetwork`]) — `None` for a session whose container reaches no network, whose
    /// programs then address only the endpoints this emulator publishes.
    network: Option<Arc<dyn python::GuestNetwork>>,
}

impl ContainerGuestPython {
    /// The seam of a container whose AWS calls are made through `aws`.
    #[must_use]
    pub fn new(aws: Option<AwsAccess>) -> Self {
        Self {
            aws,
            programs: None,
            network: None,
        }
    }

    /// The same seam, with the container's own HTTP CLIENT on it: a request a guest program
    /// sends itself goes where that client sends it ([`ContainerNetwork`]), and a child it
    /// starts resolves against the container's own programs ([`ContainerPrograms`]).
    #[must_use]
    pub fn reaching(mut self, http: ContainerHttpClient) -> Self {
        self.network = Some(Arc::new(ContainerNetwork { http: http.clone() }));
        self.programs = Some(Arc::new(ContainerPrograms::new(http)));
        self
    }
}

/// The SEAM one container's guest programs reach the rest of this emulator through, for a
/// container of a task placed in `region` holding `credential` and reached on the interfaces
/// `interface_ids` names.
///
/// What it carries is what a container's program really has:
///
/// * the CREDENTIAL every AWS call of the program presents, which is the session of the task's
///   own task role ([`super::task_role_credentials`]) — exactly the credential the CLI of that
///   container's shell signs with ([`super::container_aws_cli`]), so one call is judged one way
///   whichever program of the container made it. `None` is a task that resolves NO task role: its
///   programs locate no credential at all, so no seam is handed over and every call reports that;
/// * the ADDRESSES a connection the program OPENS may reach: the planes this emulator has opened
///   ([`::service_common::dialable_data_planes`]), among them the servers of the account's own
///   tasks ([`super::task_server_plane`]) — nothing else is reachable, because what is opened is
///   a pipe inside this process;
/// * WHERE such a connection leaves from, which is the private address of the task's own elastic
///   network interface, read off the account's own EC2 inventory
///   (`…lambda…::state::execution::vpc_network::attachment_of`). It is what the destination's
///   security groups are read against, so a packet from this task is admitted exactly where a
///   rule of those groups names it.
#[must_use]
pub fn guest_aws_access<Eng: Send + Sync + 'static>(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    engine: &Eng,
    region: &str,
    credential: &super::container_aws_cli::TaskRoleCredential,
    interface_ids: &[String],
) -> Option<AwsAccess> {
    use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::aws_api::CallerIdentity;
    use super::container_aws_cli::TaskRoleCredential;

    let identity = match credential {
        TaskRoleCredential::Session {
            access_key_id,
            secret_access_key,
            session_token,
            ..
        } => Some(CallerIdentity {
            access_key_id: access_key_id.clone(),
            secret_access_key: secret_access_key.clone(),
            session_token: session_token.clone(),
        }),
        // Nothing could be shown about the task role, so the calls present the credential the
        // framework hands this emulator's handlers, as every other in-process call between two
        // emulated services does ([`super::container_aws_cli`]).
        TaskRoleCredential::Emulator => None,
        // The task resolves no task role: its containers hold no credential, so a program that
        // makes an AWS call locates none and no seam is handed over.
        TaskRoleCredential::Absent => return None,
    };
    Some(
        AwsAccess::new(callback.clone(), region)?
            .signing_as(identity)
            .dialing_opened_planes(::service_common::dialable_data_planes::DialablePlanes::of(
                engine,
            ))
            .attached_in_vpc(
                ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::vpc_network::attachment_of(
                    engine,
                    region,
                    interface_ids,
                ),
            ),
    )
}

/// The NETWORK one container's guest programs send their requests on, as the ENGINE asks.
///
/// A program of a container is a workload AT AN ADDRESS of the account's own network, so a
/// request it sends itself — the standard library's own HTTP client, a client library that uses
/// it — goes exactly where the same request from that container's shell goes
/// ([`super::container_http_client`]): the endpoints inside its own task, a server of its own
/// task, or the server published at another workload's address when a security group on that
/// workload's interface names the packet. A packet no rule names is DROPPED, so the program is
/// left with a request that timed out rather than with a refusal — which is how a program tells
/// a filtered destination from a reachable one with nothing listening.
///
/// An address this network holds none of is left to the engine's own resolution, so a program
/// that addresses a SERVICE of this emulator still reaches it.
#[derive(Debug)]
struct ContainerNetwork {
    /// The client of the container these are the requests of, which is the one reading of where
    /// a request of that container goes.
    http: ContainerHttpClient,
}

impl python::GuestNetwork for ContainerNetwork {
    fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Option<Result<Answered, Refusal>> {
        // The headers and the body a program composed are the client's own: what the server at
        // the destination answers is read off the request's method and path
        // ([`::service_common::served_http_addresses`]), exactly as it is for the request the
        // container's shell makes, so neither decides the answer here.
        let _ = (headers, body);
        let (_path, outcome) = self.http.requested(method, url)?;
        Some(match outcome {
            RequestOutcome::Answered(answered) => Ok(Answered {
                status: answered.status,
                headers: answered
                    .content_type
                    .map(|content_type| vec![(CONTENT_TYPE_HEADER.to_string(), content_type)])
                    .unwrap_or_default(),
                body: answered.body,
            }),
            // Nothing came back at all, which is what a dropped packet leaves a client with.
            RequestOutcome::Dropped => Err(Refusal::TimedOut),
            RequestOutcome::Unserved => Err(Refusal::NotMade(
                "nothing is listening at that address".to_string(),
            )),
        })
    }
}

/// The header a response naming the media type of what it served carries.
const CONTENT_TYPE_HEADER: &str = "content-type";

/// What one guest program came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestPythonOutcome {
    /// The program ENDED on its own, with this status, having left these files in the
    /// container's filesystem and removed those paths.
    Ended {
        /// The status it exited with, which is the container's own when the program was its
        /// whole command.
        status: i32,
        /// The files it wrote or changed, by absolute path.
        wrote: Vec<(String, String)>,
        /// The paths it removed.
        removed: Vec<String>,
    },
    /// The program was never started: no interpreter of this process was free, no thread could be
    /// given to it, or the vector named no program at all. NOTHING is claimed about the container
    /// and nothing was written for it.
    NotStarted,
    /// The program STARTED and one of this emulator's own bounds stopped it. What it had already
    /// written was delivered as it wrote it; no status is claimed, because it never exited.
    GivenUp,
    /// The program STARTED and ended on an operation the environment it runs in DOES NOT
    /// PROVIDE — a port to LISTEN on, which the one contained interpreter this workspace embeds
    /// answers as an operation it does not support.
    ///
    /// Nothing is claimed about the container: the program a real container runs there goes on
    /// serving, so the status this run ended with is this emulator's own limit rather than
    /// anything the container's program produced — exactly as a COMMAND this session cannot
    /// perform claims nothing about it ([`super::container_shell`]). What the program had
    /// already written is delivered all the same, because the container really wrote it.
    NeededTheUnprovided,
    /// The program STARTED SERVING: it bound these ports and reached the call that runs its own
    /// accept loop for the life of the process, which is where a program that serves stops
    /// ([`::service_common::posix_shell_session::SERVING_LAYER_MODULE`]).
    ///
    /// `answered` is what it answered the ONE request this run carried
    /// ([`GuestPythonRun::request`]), and `None` for the run that STARTED the server — which
    /// carries no request — and for a request its handler wrote no response to.
    Serving {
        /// The ports it bound, in the order it bound them.
        ports: Vec<i32>,
        /// What it answered the request this run carried.
        answered: Option<ServedAnswer>,
        /// The files it wrote or changed while doing so, by absolute path.
        wrote: Vec<(String, String)>,
        /// The paths it removed.
        removed: Vec<String>,
    },
}

/// ONE request made to a server a container's program is listening with, as it is handed to the
/// run that answers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServedRequest {
    /// The method the client wrote.
    pub method: String,
    /// The target it wrote — the path and the query after it.
    pub path: String,
    /// The PORT it was made to, which is the one of the program's servers it is handed to.
    pub port: i32,
    /// The ADDRESS it was made FROM, which is what the program's own server reads as the
    /// client's address. `None` for a request this emulator can read no source address for.
    pub from: Option<String>,
}

/// What such a server ANSWERED one request with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServedAnswer {
    /// The status the program's own handler set.
    pub status: u16,
    /// The media type it declared, and `None` for an answer declaring none.
    pub content_type: Option<String>,
    /// The bytes of the body it wrote.
    pub body: Vec<u8>,
}

/// One guest program to run, as the session hands it over.
#[derive(Debug)]
pub struct GuestPythonRun<'a> {
    /// The name the interpreter was invoked under, which is what the program reads as its own.
    pub interpreter: &'a str,
    /// The program itself.
    pub program: &'a GuestPythonProgram,
    /// The variables the container holds, which are the environment the program runs with.
    pub environment: &'a BTreeMap<String, String>,
    /// The directory the container's program runs in, which a relative path resolves against.
    pub working_directory: &'a str,
    /// What the command was given on its own standard input — the stage before it in a pipeline,
    /// a here-document, or the file an input redirection named.
    pub standard_input: Option<&'a str>,
    /// The files the container's filesystem holds, which the run's own tree is seeded with.
    pub files: &'a BTreeMap<String, String>,
    /// How much of THIS host's own time this run may take, which the session clamps to what is
    /// left of the container run's own lifetime.
    pub host_ceiling: Duration,
    /// The ONE request this run is to answer, for a run that is a REQUEST to a server such a
    /// program started ([`super::container_servers::ContainerPythonServer`]) — `None` for the
    /// run that performs the container's own command.
    pub request: Option<&'a ServedRequest>,
}

/// Run `run`'s program on the one contained Python engine this workspace embeds, with `seam` the
/// seams it reaches this emulator through and `console` where its two streams are delivered as it
/// writes them.
///
/// SYNCHRONOUS and CPU-bound: it stands an interpreter up on a thread of its own and waits for
/// that thread, so it is called from the one caller that performs a container's program, off the
/// asynchronous executor ([`super::container_shell`]).
#[must_use]
pub fn perform_guest_python(
    run: &GuestPythonRun<'_>,
    seam: &ContainerGuestPython,
    console: &Arc<dyn GuestConsoleLines>,
) -> GuestPythonOutcome {
    // Nothing is run at all while this process is already running as many guest programs as it
    // may and none comes free in time: no status is claimed for a program that was never
    // started. A run performing the container's own program waits as long as a START waits,
    // because the agent starts a container as soon as this process can run it; a run ANSWERING a
    // request waits the far shorter span a client holding a connection open waits
    // ([`GuestPlace::taken_within`]).
    let Some(place) = GuestPlace::taken_within(if run.request.is_some() {
        SERVED_PLACE_WAIT.min(run.host_ceiling)
    } else {
        GUEST_PLACE_WAIT.min(run.host_ceiling)
    }) else {
        return GuestPythonOutcome::NotStarted;
    };
    let event = ::serde_json::to_string(&event_of(run)).unwrap_or_default();
    let environment: BTreeMap<String, String> = run.environment.clone();
    let aws = seam.aws.clone();
    let console: Arc<dyn python::GuestConsole> = Arc::new(GuestConsole(Arc::clone(console)));
    // The seams the CONTAINER supplies the run beside the invocation: where its console goes,
    // the network its own requests travel on, and the programs a child of it starts.
    let surroundings = python::GuestEnvironment::providing(seam.programs.as_ref())
        .writing_to(Some(&console))
        .on_network(seam.network.as_ref());
    let host_ceiling = run.host_ceiling;
    let (sender, receiver) = ::std::sync::mpsc::channel();
    let spawned = ::std::thread::Builder::new()
        .name("ecs-container-guest-python".to_string())
        .stack_size(RUN_STACK_BYTES)
        .spawn(move || {
            // Held for as long as the run lasts, whoever is still waiting for it: a run this
            // caller has given up on keeps its place until its thread really ends.
            let _place = place;
            let modules = vec![
                PackageModule {
                    path: format!("{KERNEL_MODULE}.py"),
                    source: KERNEL_SOURCE.to_string(),
                },
                // The SERVING LAYER under a program that binds a port: the ONE copy this
                // workspace has of the bind that reaches no operating system, the accept loop a
                // serving program is stopped at and the connection one request is handed to the
                // program's own server on
                // ([`::service_common::posix_shell_session::SERVING_LAYER_MODULE`]).
                PackageModule {
                    path: ::service_common::posix_shell_session::SERVING_LAYER_MODULE_PATH
                        .to_string(),
                    source: ::service_common::posix_shell_session::SERVING_LAYER_MODULE
                        .to_string(),
                },
            ];
            let finished = python::run_against_rooted_within(
                &python::Run {
                    modules: &modules,
                    handler: KERNEL_HANDLER,
                    // The environment the program runs with: the container's own variables,
                    // installed by the host before a line of the program is read. Nothing of
                    // THIS process's environment is in it.
                    environment: &environment,
                    // The instruction set the environment the program runs in has. A container
                    // names none here, so it is the one the engine's own runtime reports.
                    architecture:
                        ::service_com_amazonaws_lambda_awsgirapiservice::state::DEFAULT_ARCHITECTURE,
                    event: Some(&event),
                    // It is no invocation of a function: there is no request id, no invoked ARN,
                    // no client context, no tenant and no Amazon Cognito identity to report.
                    request_id: "",
                    invoked_function_arn: "",
                    client_context: None,
                    tenant_id: None,
                    cognito_identity: None,
                    budget: guest_budget(),
                    // How the program reaches the rest of this emulator through the AWS SDK the
                    // interpreter supplies it: the TASK's own seam, signed as its task role. A
                    // container this emulator can sign no call for is given none, and its
                    // programs report every call as one that was not made.
                    aws: aws.as_ref(),
                    // It is no durable execution's run, so it takes no step of one and
                    // checkpoints nothing onto one.
                    durable: None,
                    // The files the program reads and writes are the CONTAINER's own, handed
                    // over in the event and read back out of the answer, so no Amazon EFS mount
                    // of a function's own is attached here.
                    file_systems: &[],
                },
                // The clock the run's own span is read against: one the RUN drives, a tick per
                // traced event, stating what the run may take of THIS host beside it — and
                // WAITING, because a client watching the container observes it while its
                // program is still in flight, so a wait the program names really passes.
                &Clock::driven(GUEST_CLOCK_TICK)
                    .within(host_ceiling)
                    .waiting(),
                // The run's writable storage is the CONTAINER's own, served at its root: the
                // files the program opens are the container's, at the paths the commands around
                // it name them by.
                CONTAINER_STORAGE_ROOT,
                // ... and the seams around it are the CONTAINER's: its console, its network and
                // its own programs, so `subprocess` reaches the client the line of a shell
                // program beside it reaches and a request the program sends goes where that
                // container's requests go.
                &surroundings,
            );
            let _ = sender.send(finished);
        });
    if spawned.is_err() {
        return GuestPythonOutcome::NotStarted;
    }
    match receiver.recv_timeout(host_ceiling.saturating_add(GUEST_STOP_GRACE)) {
        Ok(finished) => read_outcome(&finished.completion),
        // The thread has still not answered a grace period past the host time one run may take —
        // which the engine has by then stopped the run on — so this emulator gave up on it.
        Err(_) => GuestPythonOutcome::GivenUp,
    }
}

/// Where the writable storage of a container's guest program is served: the container's own root,
/// so a path the program opens is the path the commands of that container name
/// ([`super::container_filesystem`]).
const CONTAINER_STORAGE_ROOT: &str = "/";

/// The files `filesystem` holds, by ABSOLUTE path — what a guest program's own tree is seeded
/// with, so a file the commands around it wrote is the file it opens.
///
/// Walked from the root rather than from the directory a session stands in, because a program
/// reads the container's whole filesystem by path; bounded by what one server of the same
/// container reads out of that same tree ([`super::container_servers::MAX_SERVED_FILES`],
/// [`super::container_servers::MAX_SERVED_DIRECTORIES`],
/// [`super::container_servers::MAX_SERVED_DEPTH`]) — the layer holds no more than that anyway
/// ([`super::container_filesystem::CONTAINER_LAYER_LIMITS`]), so no tree a program writes makes
/// this walk unbounded.
///
/// ONE reading for both callers: the session performing a container's command
/// ([`super::container_shell`]) and the server a program of it is listening with
/// ([`super::container_servers::ServedPythonProgram`]) hand the run the same tree.
#[must_use]
pub fn guest_files(
    filesystem: &super::container_filesystem::ContainerFilesystem,
) -> BTreeMap<String, String> {
    use ::service_common::posix_shell_files::ShellFiles as _;
    use super::container_servers::{MAX_SERVED_DEPTH, MAX_SERVED_DIRECTORIES, MAX_SERVED_FILES};

    let mut held: BTreeMap<String, String> = BTreeMap::new();
    let mut directories: Vec<(String, usize)> = vec![(CONTAINER_STORAGE_ROOT.to_string(), 0)];
    let mut walked: usize = 0;
    while let Some((directory, depth)) = directories.pop() {
        walked = walked.saturating_add(1);
        if walked > MAX_SERVED_DIRECTORIES {
            return held;
        }
        for name in filesystem.entry_names(&directory) {
            if held.len() >= MAX_SERVED_FILES {
                return held;
            }
            let path = format!("{}/{name}", directory.trim_end_matches('/'));
            if filesystem.is_directory(&path) {
                if depth < MAX_SERVED_DEPTH && directories.len() < MAX_SERVED_DIRECTORIES {
                    directories.push((path, depth.saturating_add(1)));
                }
                continue;
            }
            if let Ok(contents) = filesystem.read(&path) {
                held.insert(path, contents);
            }
        }
    }
    held
}

/// What one guest program may spend ([`MAX_GUEST_STEPS`] and the bounds beside it).
fn guest_budget() -> Budget {
    Budget {
        wall_clock: GUEST_RUN_CEILING,
        steps: MAX_GUEST_STEPS,
        memory_bytes: MAX_GUEST_MEMORY_BYTES,
        ephemeral_bytes: MAX_GUEST_SCRATCH_BYTES,
        log_bytes: MAX_GUEST_LOG_BYTES,
        response_bytes: MAX_GUEST_ANSWER_BYTES,
        recursion_limit: MAX_GUEST_RECURSION,
    }
}

/// The EVENT one run is handed: the invocation, the directory it runs in, and the files the
/// container's filesystem holds. Every file travels as base64, so bytes that are not text reach
/// the program exactly as the container holds them.
fn event_of(run: &GuestPythonRun<'_>) -> ::serde_json::Value {
    let held: ::serde_json::Map<String, ::serde_json::Value> = run
        .files
        .iter()
        .map(|(path, contents)| {
            (
                path.clone(),
                ::serde_json::Value::String(::aws_smithy_types::base64::encode(
                    contents.as_bytes(),
                )),
            )
        })
        .collect();
    let mut event = run.program.stated(run.interpreter, run.standard_input);
    if let Some(members) = event.as_object_mut() {
        members.insert(
            "workingDirectory".to_string(),
            ::serde_json::Value::String(run.working_directory.to_string()),
        );
        members.insert(
            "storage".to_string(),
            ::serde_json::json!({
                "root": CONTAINER_STORAGE_ROOT,
                "files": held,
                "maxFiles": MAX_GUEST_WRITTEN_FILES,
                "maxFileBytes": MAX_GUEST_WRITTEN_FILE_BYTES,
                "maxBytes": MAX_GUEST_ANSWER_BYTES,
                "maxDepth": MAX_GUEST_WALK_DEPTH,
            }),
        );
        // The ONE request this run is to answer, for a run that is a request to a server the
        // program started: the kernel hands it to that server through the server's own accept
        // path once the program has started serving ([`KERNEL_SOURCE`]).
        if let Some(request) = run.request {
            members.insert(
                "request".to_string(),
                ::serde_json::json!({
                    "method": request.method,
                    "path": request.path,
                    "port": request.port,
                    "from": request.from,
                }),
            );
        }
    }
    event
}

/// What the container reports for the run the interpreter answered for.
fn read_outcome(completion: &Completion) -> GuestPythonOutcome {
    match completion {
        // The kernel REPORTS what the program came to: the status it exited with and the files it
        // left ([`KERNEL_SOURCE`]).
        Completion::Returned(answered) => read_answer(answered),
        // Nothing here asks for a streaming answer, and the kernel answers one value, so a run
        // that produced one is a run nothing can be read from.
        Completion::Streamed { .. } => GuestPythonOutcome::GivenUp,
        // The KERNEL itself raised, which is not the program's own failure — it runs the program
        // inside its own guard and reports what it came to — so this is a fault of the engine
        // rather than a status the container produced.
        Completion::Raised { .. } | Completion::Internal(_) => GuestPythonOutcome::GivenUp,
        // A bound of this emulator's, or the run taking the language's own exit instead of
        // reporting: the program never exited, so no status is claimed for the container.
        Completion::Stopped(Stop::RuntimeExit { status }) => GuestPythonOutcome::Ended {
            // "The runtime exited": the language's own exit IS the program ending, with the
            // status it named, so the container exited with that status.
            status: i32::try_from(*status).unwrap_or(GUEST_FAILURE_STATUS),
            wrote: Vec::new(),
            removed: Vec::new(),
        },
        Completion::Stopped(_) => GuestPythonOutcome::GivenUp,
    }
}

/// What the program came to, read out of the document the kernel reported it in. A document this
/// service cannot read is a run nothing is known about, which claims nothing.
fn read_answer(answered: &str) -> GuestPythonOutcome {
    let Ok(document) = ::serde_json::from_str::<::serde_json::Value>(answered) else {
        return GuestPythonOutcome::GivenUp;
    };
    let Some(status) = document
        .get("exitCode")
        .and_then(::serde_json::Value::as_i64)
        .and_then(|status| i32::try_from(status).ok())
    else {
        return GuestPythonOutcome::GivenUp;
    };
    // A program that ended on an operation the environment it runs in does not PROVIDE asked
    // for something this emulator has none of, so the status it ended with is this emulator's
    // limit rather than the container's own outcome ([`KERNEL_SOURCE`]'s `_unprovided`).
    if status != EXIT_SUCCESS_STATUS
        && document
            .get("unprovided")
            .and_then(::serde_json::Value::as_bool)
            .unwrap_or_default()
    {
        return GuestPythonOutcome::NeededTheUnprovided;
    }
    let wrote = document
        .get("files")
        .and_then(::serde_json::Value::as_object)
        .map(|held| {
            let mut files: Vec<(String, String)> = held
                .iter()
                .take(MAX_GUEST_WRITTEN_FILES)
                .filter_map(|(path, encoded)| {
                    let bytes = ::aws_smithy_types::base64::decode(encoded.as_str()?).ok()?;
                    // The container's filesystem holds TEXT, so bytes that are not text are
                    // bytes it has nowhere to put: such a file is not written back.
                    Some((path.clone(), String::from_utf8(bytes).ok()?))
                })
                .collect();
            files.sort();
            files
        })
        .unwrap_or_default();
    let removed = document
        .get("removed")
        .and_then(::serde_json::Value::as_array)
        .map(|paths| {
            paths
                .iter()
                .take(MAX_GUEST_WRITTEN_FILES)
                .filter_map(|path| path.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    // A program that reached the call which runs its own accept loop is SERVING rather than
    // over: the ports it bound are ports the container is listening on from here on, and the
    // answer it wrote for the request this run carried is what that server answered
    // ([`KERNEL_SOURCE`]).
    if let Some(ports) = document
        .get("serving")
        .and_then(::serde_json::Value::as_array)
    {
        return GuestPythonOutcome::Serving {
            ports: ports
                .iter()
                .filter_map(::serde_json::Value::as_i64)
                .filter_map(|port| i32::try_from(port).ok())
                .collect(),
            answered: document.get("answer").and_then(read_served_answer),
            wrote,
            removed,
        };
    }
    GuestPythonOutcome::Ended {
        status,
        wrote,
        removed,
    }
}

/// The header a response naming the media type of what it served carries, as the serving layer
/// reports the headers the program's own server wrote.
const SERVED_CONTENT_TYPE_HEADER: &str = "content-type";

/// What the program's own server answered one request with, read out of the document the kernel
/// reported it in — `None` for a request its handler wrote no response to.
fn read_served_answer(answered: &::serde_json::Value) -> Option<ServedAnswer> {
    let status = u16::try_from(answered.get("status")?.as_u64()?).ok()?;
    let content_type = answered
        .get("headers")
        .and_then(::serde_json::Value::as_array)
        .and_then(|headers| {
            headers.iter().find_map(|header| {
                let pair = header.as_array()?;
                let name = pair.first()?.as_str()?;
                name.eq_ignore_ascii_case(SERVED_CONTENT_TYPE_HEADER)
                    .then(|| pair.get(1)?.as_str().map(str::to_string))
                    .flatten()
            })
        });
    // The body travels BASE64-encoded, because a server answers BYTES.
    let body = answered
        .get("body")
        .and_then(::serde_json::Value::as_str)
        .and_then(|encoded| ::aws_smithy_types::base64::decode(encoded).ok())
        .unwrap_or_default();
    Some(ServedAnswer {
        status,
        content_type,
        body,
    })
}

/// The PROGRAMS of one container, as a guest program of it starts them.
///
/// A program running in a container starts the container's own programs:
/// `subprocess.run(["curl", …])` reaches the very HTTP client the line `curl …` of a shell program
/// of that container reaches ([`super::container_http_client`]) — the same records of what is
/// listening, the same account network deciding whether the packet arrives, and the same
/// accounting of the bytes it moved. Nothing is performed here that that client does not perform:
/// a name this catalog holds no program for is a child that did not run, which the engine reports
/// as a program the environment does not have.
#[derive(Debug)]
pub struct ContainerPrograms {
    /// The HTTP client of the container these are the programs of.
    http: ContainerHttpClient,
}

impl ContainerPrograms {
    /// The programs of a container whose session provides `http`.
    #[must_use]
    pub fn new(http: ContainerHttpClient) -> Self {
        Self { http }
    }
}

impl EnvironmentPrograms for ContainerPrograms {
    /// The form a caller that reads one stream asks: performed through the whole invocation
    /// below, with its standard output alone reported.
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        let streams = self.run_invocation(
            &ProgramInvocation {
                name,
                arguments,
                standard_input: None,
                working_directory: "/",
                environment: &BTreeMap::new(),
                error_stream_file: None,
            },
            files,
        )?;
        Some(ProgramOutcome {
            status: streams.status,
            output: streams.output,
        })
    }

    /// ONE invocation of a program this container provides.
    fn run_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        let fetched = self.http.fetch(invocation.name, invocation.arguments)?;
        let mut output: Vec<String> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        let mut status = fetched.status;
        // The response's own PROTOCOL HEADERS, for an invocation that asked for them, exactly
        // where that client writes them.
        if let Some(headers) = fetched.headers.as_deref() {
            match &fetched.headers_to {
                HeadersTo::File(path) => {
                    if !files.write(path, headers) {
                        status = ::service_common::instance_metadata_service::WRITE_ERROR;
                    }
                }
                HeadersTo::Output => output.extend(lines_of(headers)),
                HeadersTo::Diagnostics => errors.extend(lines_of(headers)),
                HeadersTo::Nowhere => {}
            }
        }
        if let Some(document) = fetched.document.as_deref() {
            match fetched.save_to.as_deref() {
                Some(path) => {
                    if !files.write(path, document) {
                        status = ::service_common::instance_metadata_service::WRITE_ERROR;
                    }
                }
                None => output.extend(lines_of(document)),
            }
        }
        if let Some(written) = fetched.written_out.as_deref() {
            output.extend(lines_of(written));
        }
        Some(ProgramStreams {
            status,
            output,
            errors,
        })
    }

    /// The names this container provides a program under, asked without performing anything.
    fn provides(&self, name: &str) -> bool {
        super::container_http_client::http_client_invoked(name).is_some()
    }
}

/// The lines `text` was written in, which is how a program's streams are reported.
///
/// A text that does not end in a break still describes the line it wrote, and a text that does
/// describes no line after it.
fn lines_of(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

/// The KERNEL one run resolves: the program that executes what the container's vector named, as
/// `__main__`, and answers with the status it ended on and the files it left.
///
/// Ordinary Python, the way every module this workspace hands the interpreter is. It is NOT the
/// containment — that is the engine's, in host code the program cannot reach. What it is is the
/// INVOCATION: the program's own `sys.argv`; its two CONSOLE streams, each write handed to the
/// host as the program makes it, so the container's log stream carries its lines while it is
/// still running; what the command read on standard input installed as the program's own
/// `sys.stdin`; and the status it ended on, which is zero for a program that ran to its end, the
/// status a `SystemExit` named, and one for a program an uncaught exception ended, as the
/// interpreter itself exits for each.
///
/// It is also the two crossings between the run's own filesystem and the CONTAINER's: the files
/// the container holds are put in that filesystem before a line of the program is read, and what
/// the program LEFT — the files it wrote or changed and the ones it removed, as the difference
/// from what it was handed — is answered for the host to write back.
const KERNEL_SOURCE: &str = r#"
"""The program one container's `python3` command runs."""

import base64
import errno
import io
import os
import socket
import sys
import traceback

import _lambda_host
import _served_program

# The error an operation the environment this program runs in DOES NOT PROVIDE answers with:
# the interpreter's own socket module answers it for a port to LISTEN on and for a connection
# to accept on one, which is the operation a program that SERVES asks for.
# The guest socket shim reports the Linux value even on Darwin, where the
# interpreter's errno module may expose a different platform constant.
_OPERATION_NOT_SUPPORTED = getattr(socket, "_EOPNOTSUPP", errno.EOPNOTSUPP)

# The modules of the ENVIRONMENT whose unsupported operations are this emulator's limit rather
# than the program's own doing: the socket interface the runtime supplies.
_ENVIRONMENT_MODULES = (socket.__file__,)

# The address the program's own server reads as the client's where this emulator can read none
# for the request: a request whose source cannot be read reaches no server of a container at
# all (`super::task_reachability`), so this stands only for a run made with no request.
_UNKNOWN_CLIENT_ADDRESS = "127.0.0.1"


class _Stream(io.TextIOBase):
    """One console stream of the program, delivered to the host AS IT IS WRITTEN.

    A container's program is a process: what it writes is in its log stream while it is still
    running, so every write crosses to the host here instead of being kept for the end of the
    run.

    `delivering` is false while a run that is ANSWERING A REQUEST replays the program that
    started the server: those lines were written — and delivered — when the server started, and
    the container wrote them once. What the handler writes WHILE answering is delivered, because
    that is what the running server is writing now."""

    delivering = True

    def __init__(self, errors):
        self._errors = errors

    def writable(self):
        return True

    def write(self, text):
        if not isinstance(text, str):
            text = str(text)
        if text and _Stream.delivering:
            _lambda_host.console(self._errors, text)
        return len(text)

    def writelines(self, lines):
        for line in lines:
            self.write(line)

    def flush(self):
        return None

    def isatty(self):
        return False


def _ran(event, namespace):
    """Execute what the invocation named, as `__main__`."""
    module = event.get("module")
    if module:
        import runpy

        runpy.run_module(module, run_name="__main__", alter_sys=True)
        return
    path = event.get("file")
    if path:
        with open(path, "r") as held:
            source = held.read()
        name = path
    else:
        source = event.get("source") or ""
        name = "<string>"
    exec(compile(source, name, "exec"), namespace)


def _reported(err):
    """The traceback of the exception in flight, as the interpreter writes one.

    The frames of this KERNEL are dropped, so the traceback names the program's own frames and
    nothing of the module that ran it — which is what the interpreter writes for a program it
    runs itself."""
    kind, value, frames = sys.exc_info()
    inner = frames
    while inner is not None and inner.tb_frame.f_code.co_filename == __file__:
        inner = inner.tb_next
    err.write("".join(traceback.format_exception(kind, value, inner or frames)))


def _storage(event):
    """What the host stated about the CONTAINER's filesystem: where it is served, what it holds
    and the bounds the files of it cross this boundary under."""
    stated = event.get("storage") or {}
    return {
        "root": stated.get("root") or "/",
        "files": stated.get("files") or {},
        "maxFiles": int(stated.get("maxFiles") or 0),
        "maxFileBytes": int(stated.get("maxFileBytes") or 0),
        "maxBytes": int(stated.get("maxBytes") or 0),
        "maxDepth": int(stated.get("maxDepth") or 0),
    }


def _put(path, encoded):
    """Write the BYTES `encoded` carries at `path`, with the directories above it."""
    directory = path.rsplit("/", 1)[0]
    try:
        if directory and not os.path.isdir(directory):
            os.makedirs(directory)
        with open(path, "wb") as stream:
            stream.write(base64.b64decode(encoded))
    except OSError:
        pass
    except ValueError:
        pass


def _held(storage):
    """Put what the CONTAINER holds in this run's filesystem, before a line of the program is
    read: the files its image shipped and the ones the commands around the program wrote, at the
    container's own paths."""
    sent = storage["files"]
    for path in sorted(sent):
        _put(path, sent[path])
    return sent


def _content(path, limit):
    """What the file at `path` holds, as the base64 that crosses back — `None` for a file larger
    than one of this crossing may be, and for one this run cannot read at all."""
    try:
        with open(path, "rb") as stream:
            held = stream.read(limit + 1)
    except OSError:
        return None
    except ValueError:
        return None
    if len(held) > limit:
        return None
    return base64.b64encode(held).decode("ascii"), len(held)


def _walked(path, depth, found, held, storage):
    """Collect the files under the directory `path`, in path order and within the bounds."""
    if depth <= 0:
        return
    try:
        names = sorted(os.listdir(path))
    except OSError:
        return
    for name in names:
        entry = path.rstrip("/") + "/" + name
        if os.path.isdir(entry):
            _walked(entry, depth - 1, found, held, storage)
            continue
        if len(found) >= storage["maxFiles"] or held[0] >= storage["maxBytes"]:
            return
        content = _content(entry, storage["maxFileBytes"])
        if content is None:
            continue
        held[0] = held[0] + content[1]
        found[entry] = content[0]


def _left(storage, sent):
    """What the program LEFT in the container: the files it wrote or changed, and the ones it
    removed.

    The DIFFERENCE from what the run was handed, so what crosses back is what the program really
    changed: a file it only read is not written again, and a path it removed is reported as
    removed rather than as a file the walk did not find (which a bound could also be)."""
    found = {}
    _walked(storage["root"], storage["maxDepth"], found, [0], storage)
    written = {}
    for path in sorted(found):
        if sent.get(path) != found[path]:
            written[path] = found[path]
    removed = [path for path in sorted(sent) if not os.path.exists(path)]
    return written, removed


def _unprovided(failure):
    """Whether `failure` is an operation the ENVIRONMENT does not provide rather than anything
    the program computed: an unsupported-operation error raised inside one of the environment's
    own modules (`_ENVIRONMENT_MODULES`) — which is what a program asking for a port to listen
    on is answered.

    Read off the frame the error was RAISED in, so a program that raises one of its own is not
    read as having asked for anything."""
    if not isinstance(failure, OSError) or failure.errno != _OPERATION_NOT_SUPPORTED:
        return False
    frames = getattr(failure, "__traceback__", None)
    raised = None
    while frames is not None:
        raised = frames
        frames = frames.tb_next
    if raised is None:
        return False
    named = raised.tb_frame.f_code.co_filename
    return named in _ENVIRONMENT_MODULES


def main(event, context):
    storage = _storage(event)
    sent = _held(storage)
    working = event.get("workingDirectory") or storage["root"]
    try:
        os.chdir(working)
    except OSError:
        working = storage["root"]
    # The directory the program was started in is the first place its own `import` looks, which
    # is what the interpreter puts on `sys.path` for a program it runs out of one.
    if working not in sys.path:
        sys.path.insert(0, working)
    out = _Stream(False)
    err = _Stream(True)
    given = io.StringIO(event.get("stdin") or "")
    namespace = {"__name__": "__main__", "__file__": event.get("file") or ""}
    held_out, held_err, held_argv = sys.stdout, sys.stderr, sys.argv
    held_in = sys.stdin
    sys.stdout, sys.stderr, sys.stdin = out, err, given
    sys.argv = list(event.get("argv") or [""])
    status = 0
    unprovided = False
    serving = None
    answer = None
    # The layer under a program that BINDS A PORT, in place before a line of the program is
    # read: the bind reaches no operating system, and the call that would run the program's own
    # accept loop for the life of the process is where the program stops.
    _served_program.install()
    requested = event.get("request") or None
    # A run that is ANSWERING a request replays the program that started the server, whose own
    # lines the container wrote once already (see `_Stream`).
    _Stream.delivering = requested is None
    try:
        try:
            _ran(event, namespace)
        except SystemExit as ended:
            code = ended.code
            if code is None:
                status = 0
            elif isinstance(code, int):
                status = code
            else:
                # "If another type of object is passed, ... it is printed to stderr and results
                # in an exit code of 1."
                err.write(str(code) + "\n")
                status = 1
        except _served_program.Serving:
            # The program is SERVING: it bound its ports and reached its own accept loop, which
            # a program that serves does not return from.
            serving = _served_program.bound_ports()
            if requested is not None:
                _Stream.delivering = True
                # WHO the request came from, as the program's own server reads a client's
                # address off its connection.
                _served_program.CLIENT_ADDRESS = (
                    str(requested.get("from") or _UNKNOWN_CLIENT_ADDRESS),
                    0,
                )
                port = requested.get("port")
                try:
                    port = int(port)
                except (TypeError, ValueError):
                    port = 0
                answer = _served_program.answer(
                    _served_program.server_on(port), requested
                )
        except BaseException as failure:
            _reported(err)
            unprovided = _unprovided(failure)
            status = 1
    finally:
        _Stream.delivering = True
        sys.stdout, sys.stderr, sys.argv = held_out, held_err, held_argv
        sys.stdin = held_in
    written, removed = _left(storage, sent)
    reported = {
        "exitCode": status,
        "unprovided": unprovided,
        "files": written,
        "removed": removed,
    }
    if serving is not None:
        reported["serving"] = serving
        reported["answer"] = answer
    return reported
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// A console that KEEPS what it was handed, so a case can read what the program wrote.
    #[derive(Debug, Default)]
    struct Kept(::std::sync::Mutex<Vec<(bool, String)>>);

    impl GuestConsoleLines for Kept {
        fn wrote(&self, errors: bool, text: &str) {
            self.0
                .lock()
                .unwrap_or_else(::std::sync::PoisonError::into_inner)
                .push((errors, text.to_string()));
        }
    }

    impl Kept {
        /// What was written on one of the two streams, joined as the program wrote it.
        fn stream(&self, errors: bool) -> String {
            self.0
                .lock()
                .unwrap_or_else(::std::sync::PoisonError::into_inner)
                .iter()
                .filter(|(stream, _)| *stream == errors)
                .map(|(_, text)| text.clone())
                .collect()
        }
    }

    /// One row of the run table: the program a container's vector names, the files its container
    /// holds, and what the run must come to.
    #[derive(Debug)]
    struct RunCase {
        case: &'static str,
        /// The words after the interpreter.
        words: Vec<String>,
        /// What the command reads on its own standard input.
        standard_input: Option<String>,
        /// The files the container's filesystem holds before the program runs.
        files: Vec<(String, String)>,
        /// What the program must write on standard output, and on standard error.
        output: String,
        errors_carry: Option<&'static str>,
        /// The status it must exit with.
        status: i32,
        /// The file it must leave in the container's filesystem.
        left: Option<(String, String)>,
    }

    /// RULE: a container's Python PROGRAM is RUN — over the container's own environment,
    /// filesystem and standard input — its two streams are delivered as it writes them, the
    /// status it exits with is what the run reports, and the files it left come back.
    ///
    /// The rows span the forms a vector carries a program in, what a program does with its
    /// environment and its files, and the three ways a program ends: returning, exiting with a
    /// status of its own, and raising.
    #[test]
    fn a_container_program_is_run_and_what_it_wrote_and_left_comes_back() {
        for row in run_cases() {
            let program = guest_python_program(&row.words)
                .unwrap_or_else(|| panic!("case {:?}: expected an invocation", row.case));
            let environment: BTreeMap<String, String> =
                [(VARIABLE.to_string(), VALUE.to_string())].into_iter().collect();
            let files: BTreeMap<String, String> = row.files.iter().cloned().collect();
            let kept: Arc<Kept> = Arc::new(Kept::default());
            let console: Arc<dyn GuestConsoleLines> = Arc::clone(&kept) as Arc<dyn GuestConsoleLines>;
            let outcome = perform_guest_python(
                &GuestPythonRun {
                    interpreter: "python3",
                    program: &program,
                    environment: &environment,
                    working_directory: "/",
                    standard_input: row.standard_input.as_deref(),
                    files: &files,
                    host_ceiling: GUEST_HOST_CEILING,
                    request: None,
                },
                &ContainerGuestPython::default(),
                &console,
            );
            let kept = &*kept;
            assert_eq!(
                kept.stream(false),
                row.output,
                "case {:?}: expected standard output to carry {:?}, got {:?}",
                row.case,
                row.output,
                kept.stream(false)
            );
            if let Some(carried) = row.errors_carry {
                let errors = kept.stream(true);
                assert!(
                    errors.contains(carried),
                    "case {:?}: expected standard error to carry {carried:?}, got {errors:?}",
                    row.case
                );
            }
            let GuestPythonOutcome::Ended {
                status,
                wrote,
                removed,
            } = &outcome
            else {
                panic!(
                    "case {:?}: expected the program to end with a status, got {outcome:?}",
                    row.case
                );
            };
            assert_eq!(
                *status, row.status,
                "case {:?}: expected the program to exit with {}, got {status}",
                row.case, row.status
            );
            assert!(
                removed.is_empty(),
                "case {:?}: expected no path to be reported as removed, got {removed:?}",
                row.case
            );
            if let Some((path, contents)) = row.left.as_ref() {
                assert!(
                    wrote.iter().any(|(left, held)| left == path && held == contents),
                    "case {:?}: expected the program to leave {contents:?} at {path}, got \
                     {wrote:?}",
                    row.case
                );
            }
        }
    }

    /// The variable the container of those rows holds, and its value.
    const VARIABLE: &str = "GUEST_TOKEN";
    const VALUE: &str = "a value of the container's own";

    /// The rows of that table.
    fn run_cases() -> Vec<RunCase> {
        let words = |given: &[&str]| -> Vec<String> {
            given.iter().map(|word| (*word).to_string()).collect()
        };
        vec![
            RunCase {
                case: "the source on the command line",
                words: words(&["-c", "print('written')"]),
                standard_input: None,
                files: Vec::new(),
                output: "written\n".to_string(),
                errors_carry: None,
                status: 0,
                left: None,
            },
            RunCase {
                case: "a program that reads its container's environment",
                words: words(&["-c", "import os\nprint(os.environ['GUEST_TOKEN'])"]),
                standard_input: None,
                files: Vec::new(),
                output: format!("{VALUE}\n"),
                errors_carry: None,
                status: 0,
                left: None,
            },
            RunCase {
                case: "a SCRIPT of the container's own filesystem",
                words: words(&["/srv/app.py", "first"]),
                standard_input: None,
                files: vec![(
                    "/srv/app.py".to_string(),
                    "import sys\nprint(sys.argv[1])\n".to_string(),
                )],
                output: "first\n".to_string(),
                errors_carry: None,
                status: 0,
                left: None,
            },
            RunCase {
                case: "a program that reads a file its container holds and writes another",
                words: words(&[
                    "-c",
                    "held = open('/srv/in.txt').read().strip()\n\
                     open('/srv/out.txt', 'w').write(held + ' seen\\n')\n\
                     print(held)",
                ]),
                standard_input: None,
                files: vec![("/srv/in.txt".to_string(), "held\n".to_string())],
                output: "held\n".to_string(),
                errors_carry: None,
                status: 0,
                left: Some(("/srv/out.txt".to_string(), "held seen\n".to_string())),
            },
            RunCase {
                case: "the program the interpreter reads on standard input",
                words: words(&["-"]),
                standard_input: Some("print('from the stream')\n".to_string()),
                files: Vec::new(),
                output: "from the stream\n".to_string(),
                errors_carry: None,
                status: 0,
                left: None,
            },
            RunCase {
                case: "a program reading what the command was piped",
                words: words(&["-c", "import sys\nprint(sys.stdin.read().strip())"]),
                standard_input: Some("piped in\n".to_string()),
                files: Vec::new(),
                output: "piped in\n".to_string(),
                errors_carry: None,
                status: 0,
                left: None,
            },
            RunCase {
                case: "a program that exits with a status of its own",
                words: words(&["-c", "import sys\nprint('before')\nsys.exit(42)"]),
                standard_input: None,
                files: Vec::new(),
                output: "before\n".to_string(),
                errors_carry: None,
                status: 42,
                left: None,
            },
            RunCase {
                case: "a program an uncaught exception ends",
                words: words(&["-c", "raise ValueError('the program says so')"]),
                standard_input: None,
                files: Vec::new(),
                output: String::new(),
                errors_carry: Some("ValueError: the program says so"),
                status: 1,
                left: None,
            },
        ]
    }

    /// RULE: a container's argument vector names the Python interpreter by the name `PATH`
    /// resolution finds it under or by a path whose final component is that name — `python`,
    /// `python3` and the version-qualified `python3.<minor>` a release installs — and nothing
    /// else.
    ///
    /// The rows span the spellings a vector uses (bare name, absolute path, a path of another
    /// directory), the versions a release qualifies it with, and the names that are NOT this
    /// interpreter (the second major version this emulator has none of, another language's
    /// runtime, a name that only starts the same way).
    #[test]
    fn the_interpreter_is_named_by_every_spelling_a_vector_names_it_with() {
        // (the word the vector carries, whether it names this interpreter)
        let cases: &[(&str, bool)] = &[
            ("python3", true),
            ("python", true),
            ("python3.12", true),
            ("python3.9", true),
            ("/usr/bin/python3", true),
            ("/var/lang/bin/python3.12", true),
            ("./python3", true),
            ("python2", false),
            ("python2.7", false),
            ("python3.", false),
            ("python3.x", false),
            ("pythonic", false),
            ("node", false),
            ("sh", false),
            ("", false),
        ];
        for (word, named) in cases {
            assert_eq!(
                interpreter_named(word),
                *named,
                "case {word:?}: expected interpreter_named to answer {named}"
            );
        }
    }

    /// The words of one invocation, as a vector carries them.
    fn words(given: &[&str]) -> Vec<String> {
        given.iter().map(|word| (*word).to_string()).collect()
    }

    /// RULE: the words after the interpreter name the program it runs — the source on `-c`, the
    /// module on `-m`, the script a path names, or standard input (`-`) — with the interpreter's
    /// own options in front of it read and passed over, and the words after the program its
    /// positional arguments.
    ///
    /// The rows span every form, the options that may stand in front of each (joined and
    /// separate, with and without a value), the arguments after the program, and the invocations
    /// that name NO program: the bare interpreter, the options that print and exit, and an
    /// option whose operand is missing.
    #[test]
    fn the_program_an_invocation_names_is_read_off_its_words() {
        // (case, the words after the interpreter, the program they name)
        let cases: &[(&str, &[&str], Option<GuestPythonProgram>)] = &[
            (
                "a source on the command line",
                &["-c", "print(1)"],
                Some(GuestPythonProgram::Command {
                    source: "print(1)".to_string(),
                    arguments: Vec::new(),
                }),
            ),
            (
                "a source with arguments after it",
                &["-c", "import sys", "first", "second"],
                Some(GuestPythonProgram::Command {
                    source: "import sys".to_string(),
                    arguments: words(&["first", "second"]),
                }),
            ),
            (
                "a source behind the unbuffered option",
                &["-u", "-c", "print(1)"],
                Some(GuestPythonProgram::Command {
                    source: "print(1)".to_string(),
                    arguments: Vec::new(),
                }),
            ),
            (
                "a source behind joined options",
                &["-Bu", "-c", "print(1)"],
                Some(GuestPythonProgram::Command {
                    source: "print(1)".to_string(),
                    arguments: Vec::new(),
                }),
            ),
            (
                "a source behind an option carrying a separate value",
                &["-W", "ignore", "-c", "print(1)"],
                Some(GuestPythonProgram::Command {
                    source: "print(1)".to_string(),
                    arguments: Vec::new(),
                }),
            ),
            (
                "a source behind an option carrying a joined value",
                &["-Wignore", "-c", "print(1)"],
                Some(GuestPythonProgram::Command {
                    source: "print(1)".to_string(),
                    arguments: Vec::new(),
                }),
            ),
            (
                "a script of the container's filesystem",
                &["/var/task/guest.py"],
                Some(GuestPythonProgram::Script {
                    path: "/var/task/guest.py".to_string(),
                    arguments: Vec::new(),
                }),
            ),
            (
                "a script with arguments after it",
                &["app.py", "--once", "-c"],
                Some(GuestPythonProgram::Script {
                    path: "app.py".to_string(),
                    arguments: words(&["--once", "-c"]),
                }),
            ),
            (
                "a module",
                &["-m", "guest.probe"],
                Some(GuestPythonProgram::Module {
                    module: "guest.probe".to_string(),
                    arguments: Vec::new(),
                }),
            ),
            (
                "a module with arguments after it",
                &["-m", "guest.probe", "8080"],
                Some(GuestPythonProgram::Module {
                    module: "guest.probe".to_string(),
                    arguments: words(&["8080"]),
                }),
            ),
            (
                "the program on standard input",
                &["-"],
                Some(GuestPythonProgram::StandardInput {
                    arguments: Vec::new(),
                }),
            ),
            (
                "the program on standard input with arguments",
                &["-", "first"],
                Some(GuestPythonProgram::StandardInput {
                    arguments: words(&["first"]),
                }),
            ),
            ("no program at all", &[], None),
            ("the usage option, which exits", &["-h"], None),
            ("the version option, which exits", &["-V"], None),
            ("a source option with no source", &["-c"], None),
            ("a module option with no module", &["-m"], None),
            ("an option this reading does not know", &["-Z", "x"], None),
        ];
        for (case, given, expected) in cases {
            let read = guest_python_program(&words(given));
            assert_eq!(
                read.as_ref(),
                expected.as_ref(),
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: the form whose program is STANDARD INPUT is the one form whose text the session has
    /// to hand over, so it is the only one that reads it.
    #[test]
    fn only_the_standard_input_form_reads_the_program_off_that_stream() {
        let cases: &[(&str, &[&str], bool)] = &[
            ("the program on standard input", &["-"], true),
            ("a source on the command line", &["-c", "print(1)"], false),
            ("a script", &["app.py"], false),
            ("a module", &["-m", "app"], false),
        ];
        for (case, given, reads) in cases {
            let read = guest_python_program(&words(given))
                .unwrap_or_else(|| panic!("case {case:?}: expected an invocation to be read"));
            assert_eq!(
                read.reads_standard_input(),
                *reads,
                "case {case:?}: expected reads_standard_input to answer {reads}, got {read:?}"
            );
        }
    }

    /// RULE: what one program `sys.argv` carries is the interpreter's own: the path for a
    /// script, the module's name for a module, and the interpreter's own spelling of the two
    /// forms that carry the program on the command line — with the words after the program after
    /// it.
    #[test]
    fn the_argument_vector_one_program_runs_with_is_the_interpreters_own() {
        let cases: &[(&str, &[&str], &[&str])] = &[
            (
                "a source on the command line",
                &["-c", "print(1)", "first"],
                &["-c", "first"],
            ),
            (
                "a script",
                &["/var/task/app.py", "--once"],
                &["/var/task/app.py", "--once"],
            ),
            ("a module", &["-m", "app.probe"], &["app.probe"]),
            ("the program on standard input", &["-", "x"], &["-", "x"]),
        ];
        for (case, given, expected) in cases {
            let read = guest_python_program(&words(given))
                .unwrap_or_else(|| panic!("case {case:?}: expected an invocation to be read"));
            let stated = read.stated("python3", Some("on the stream"));
            let argv: Vec<String> = stated
                .get("argv")
                .and_then(::serde_json::Value::as_array)
                .unwrap_or(&Vec::new())
                .iter()
                .filter_map(|word| word.as_str().map(str::to_string))
                .collect();
            assert_eq!(
                argv,
                words(expected),
                "case {case:?}: expected the program's argv to be {expected:?}, got {argv:?}"
            );
        }
    }

    /// RULE: the text the command read on standard input is the program's own `sys.stdin` —
    /// except for the form whose PROGRAM that stream is, which is handed the text as its source
    /// and reads an empty stream, exactly as the interpreter leaves it.
    #[test]
    fn the_text_on_standard_input_is_the_programs_own_stream_or_the_program_itself() {
        let text = "print('from the stream')\n";
        let cases: &[(&str, &[&str], Option<&str>, &str)] = &[
            (
                "a source on the command line",
                &["-c", "print(1)"],
                Some("print(1)"),
                text,
            ),
            ("a script", &["app.py"], None, text),
            ("a module", &["-m", "app"], None, text),
            ("the program on standard input", &["-"], Some(text), ""),
        ];
        for (case, given, source, stdin) in cases {
            let read = guest_python_program(&words(given))
                .unwrap_or_else(|| panic!("case {case:?}: expected an invocation to be read"));
            let stated = read.stated("python3", Some(text));
            let held = stated.get("source").and_then(::serde_json::Value::as_str);
            assert_eq!(
                held, *source,
                "case {case:?}: expected the source {source:?}, got {held:?}"
            );
            let held = stated
                .get("stdin")
                .and_then(::serde_json::Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                held, *stdin,
                "case {case:?}: expected the program's own stream to carry {stdin:?}, got \
                 {held:?}"
            );
        }
    }
}
