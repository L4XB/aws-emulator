// SPDX-License-Identifier: CC0-1.0

//! The CONTAINERS of a pod a node took: the program each one runs, and what the pod
//! reports from having run it.
//!
//! # The rule this module implements
//!
//! A pod's work is its containers' programs. `Container.command` is "entrypoint array
//! ... the container image's ENTRYPOINT is used if this is not provided" and
//! `Container.args` "arguments to the entrypoint", so the two together are the argument
//! vector a container runs — and what the pod reports is what running that vector did.
//! Once the node's kubelet has pulled the images ([`super::kubernetes_image_pull`]) it
//! creates and starts those containers, so `Pod.status.phase` leaves the phase a pod
//! nothing has started is in: it is `Running` while a container of the pod is running,
//! each `status.containerStatuses[].state` carries `running`, and the terminal phase is
//! the one the containers' exit statuses and the pod's `restartPolicy` decide —
//! `Succeeded` where "all containers in the pod have terminated in success", `Failed`
//! where "at least one container has terminated in failure", and neither for a policy
//! that starts a terminated container again. A terminated container reports the status
//! its program exited with beside the reason the runtime words for it:
//! [`TERMINATED_REASON_COMPLETED`] for a program that exited zero and
//! [`TERMINATED_REASON_ERROR`] for one that did not.
//!
//! # How a program is performed — and what "performed" excludes
//!
//! IN THIS PROCESS, and no process is started for it: there is no
//! `std::process::Command` here, no host `PATH` resolution, no host file opened or
//! written, no host environment variable read and no socket. The one session this
//! workspace holds for a caller-declared program does the work
//! ([`::service_common::posix_shell_session`], which the Amazon ECS, AWS Batch and
//! Amazon SageMaker crates drive for their own containers' commands): the GRAMMAR is a
//! parser crate's — it builds a syntax tree and runs nothing — and what answers a
//! command is a FIXED CATALOG of session-local utilities whose whole effect is inside
//! the session itself (its output, its status, its variables and the in-memory tree its
//! file utilities work over). So this is not a shell with the host behind it: a command
//! the catalog does not name, and every command form and expansion the session does not
//! perform, FAILS CLOSED with the status a shell answers for a command it could not run.
//!
//! # What the CONTAINER has around that program
//!
//! What the kubelet put in the container is there for its program: the cluster's own DNS
//! ([`super::kubernetes_cluster_dns`]) is both the resolver configuration written into the
//! container's file system and the lookup client installed beside the session's catalog, so a
//! program that resolves a Service name is answered out of the cluster's own objects. A pod
//! this emulator states no resolver configuration for gets neither, and the lookup client is
//! then a command nothing provides, like any other.
//!
//! Every bound is the emulator's, held in code the program cannot reach: the session's
//! own budget on how many commands one run performs, how long and how deeply nested a
//! line may be, how far a word may expand and how much its tree may hold, beside
//! [`MAX_PROGRAM_WORDS`] and [`MAX_PROGRAM_WORD_BYTES`] on the vector itself,
//! [`MAX_CONTAINERS_PERFORMED_PER_POD`] on how many programs one pod buys, and
//! [`MAX_CONTAINER_RUNS_PER_REQUEST`] on how many pods one request runs the containers
//! of. The work is synchronous and CPU-bound, so it is performed off the request worker
//! ([`settle_due_runs`]), one pod per hop, and the worker serving the request is released
//! while it runs.
//!
//! # What a program WROTE
//!
//! The node keeps a LOG FILE for every container it starts, which is what a client reads
//! back through the pod's `log` subresource ([`super::kubernetes_pod_logs`]): the lines the
//! session reported are recorded on the pod beside what each container's program did,
//! bounded by [`MAX_LOG_LINES_PER_CONTAINER`], [`MAX_LOG_LINE_BYTES`] and
//! [`MAX_LOG_BYTES_PER_POD`] across the whole pod. What something else DELIVERS is that
//! same recording — a pod on AWS Fargate capacity, whose log router delivers what its
//! containers wrote to the destination the cluster's `aws-logging` ConfigMap names
//! ([`super::kubernetes_fargate_logging`]) — so a client reading the log and a destination
//! receiving it cannot disagree about what a container wrote.
//!
//! # A container nothing performed CLAIMS NOTHING
//!
//! Whether the declared vector is one this emulator can perform at all is decided BEFORE
//! anything is performed ([`performable_program`]). A container overrides the two HALVES of
//! that vector independently — `command` is the "entrypoint array" and "the container
//! image's ENTRYPOINT is used if this is not provided", `args` the "arguments to the
//! entrypoint" and "the container image's CMD is used if this is not provided" — so a
//! container declaring neither runs the program its IMAGE declares and one declaring `args`
//! alone runs those arguments after the image's entry point, each half coming from the
//! REGISTRY that serves that image ([`DueRun::with_image_programs`]). Such a container is
//! performed exactly like one whose manifest named the whole vector. A container whose image
//! no registry of this emulator states a program for and one naming a program the catalog
//! does not hold are [`ContainerRun::NotPerformed`], which carries no exit
//! status and no output. Nothing ran, so nothing of a run is reported: such a container
//! reports the runtime's own reason for one it could not start
//! ([`super::kubernetes_objects::POD_START_ERROR_REASON`]) and the sentence naming that
//! condition, never an exit status, and the pod ends in the phase Kubernetes reports for
//! containers that terminated without running.
//!
//! # A container its policy starts again
//!
//! `restartPolicy` "Always" starts every container that terminates again and
//! "OnFailure" starts one that terminated in failure again, so under neither does the
//! pod reach a phase a terminated pod reports: the kubelet keeps that container
//! running, which is what such a pod reports. The program is performed ONCE — nothing
//! of a second run is recorded, and no restart count is claimed for one — so what the
//! pod reports is the container running, and the status it exited with is reported only
//! where its policy does not start it again.
//!
//! # When it is performed
//!
//! When the node TAKES the pod, which is the instant its containers are owed their start
//! ([`super::kubernetes_objects::PodObject::concludes_at`]) and the instant the kubelet's
//! pull was made at. It is materialised like every other clock-owed step of this
//! service: the pods whose containers are owed a start and whose images were pulled are
//! read, each one's programs are performed, and the outcome is written back with the
//! events the kubelet recorded for it. It happens ONCE per pod (a pod that already
//! carries an outcome is not run again), and the clock then materialises it — the move
//! into `Running` and the terminal phase one span later are both read off that one
//! recording, so what a pod reports never depends on how quickly anybody called.
//!
//! LOCK ORDER: the programs are performed with NO store of this service held, and off the
//! request worker, which is why this runs before the request to the cluster's API server
//! is served at all ([`super::kubernetes_api::serve`]) rather than inside the routing.

use ::std::sync::{Arc, Mutex};

use ::service_common::posix_shell_session::{
    OutputLimits, SessionConfig, ShellSession, BUILT_IN_COMMANDS, VOLUME_COMMANDS,
};

use super::kubernetes_cluster_dns::{PodDns, RESOLV_CONF_PATH};
use super::kubernetes_container_aws_cli::{
    self as container_aws_cli, ContainerAwsDelivery, PodContainerAwsCli, ProjectedIdentity,
    ProjectedTokenFile,
};
use super::kubernetes_container_http_client::PodNetwork;
use super::kubernetes_container_sources::{ContainerSources, MountedFile};
use super::kubernetes_events::{
    EventObject, RecordedEvent, EVENT_SOURCE_KUBELET, EVENT_TYPE_NORMAL, EVENT_TYPE_WARNING,
    INVOLVED_KIND_POD,
};
use super::kubernetes_fargate_logging::{
    self as fargate_logging, CloudWatchOutput, ContainerOutput, PodLogDelivery,
};
use super::kubernetes_pod_logs::{
    MAX_LOG_BYTES_PER_POD, MAX_LOG_LINES_PER_CONTAINER, MAX_LOG_LINE_BYTES,
};
use super::kubernetes_pod_hostname::PodHostname;
use super::kubernetes_pod_servers::{self, PodServing, StartedServer};
use super::kubernetes_persistent_volumes::{ClaimMount, WrittenVolume};
use super::kubernetes_image_pull::{PullRegistries, PULL_REASON_FAILED};
use super::kubernetes_objects::{
    ClusterObjects, POD_NO_CONTAINER_RUNTIME_MESSAGE, POD_PHASE_FAILED, POD_PHASE_SUCCEEDED,
};
use super::kubernetes_pod_spec::{
    MAX_CONTAINERS_PER_POD, POD_RESTART_POLICY_ALWAYS, POD_RESTART_POLICY_NEVER,
};
use super::pod_identity_plane::{AuthPlane, WebIdentityRedeemers};
use super::ComAmazonawsEksAwswesleyfrontendState as ServiceStore;
use super::*;

/// The status a program that completed its work exits with, which is what tells a
/// container that terminated in success from one that terminated in failure.
const EXIT_SUCCESS: i32 = 0;

/// The `state.terminated.reason` of a container whose program ran to completion and
/// exited [`EXIT_SUCCESS`], and the one of a container whose program exited with any
/// other status — the two reasons a container runtime words a terminated container with.
pub const TERMINATED_REASON_COMPLETED: &str = "Completed";
/// See [`TERMINATED_REASON_COMPLETED`].
pub const TERMINATED_REASON_ERROR: &str = "Error";

/// The `reason` a kubelet records when it CREATED a container of a pod, and the one it
/// records when it STARTED it — the two steps a kubelet takes once an image is pulled.
pub const CONTAINER_REASON_CREATED: &str = "Created";
/// See [`CONTAINER_REASON_CREATED`].
pub const CONTAINER_REASON_STARTED: &str = "Started";

/// How many containers of ONE pod a run performs, and so how many shell sessions one pod
/// manifest buys.
///
/// EMULATOR ceiling, stated where the programs are built rather than only where the
/// manifest is admitted: performing a container's program is CPU-bound work, so how much
/// of it one pod can ask for is bounded here. It is the ceiling the API server already
/// holds a pod's container list to ([`MAX_CONTAINERS_PER_POD`]), so no pod this server
/// admits has a container past it; a container past it would be one nothing was performed
/// for, which claims no status.
pub const MAX_CONTAINERS_PERFORMED_PER_POD: usize = MAX_CONTAINERS_PER_POD;

/// How many words one container's argument vector may carry, and how many bytes one of
/// those words may be.
///
/// EMULATOR ceilings: the words are a caller's, so a vector past either one names no
/// program at all and nothing is performed for it.
pub const MAX_PROGRAM_WORDS: usize = 200;
/// See [`MAX_PROGRAM_WORDS`].
pub const MAX_PROGRAM_WORD_BYTES: usize = 4 * 1024;

/// How many pods one request runs the containers of.
///
/// CHOSEN, under the rule the image pulls one request settles follow
/// ([`super::kubernetes_image_pull`]): performing a caller's program is CPU-bound work
/// and the pods owed one accumulate while nobody calls, so one request never performs
/// more than this many. The rest stay due and are performed by the next request;
/// nothing is lost, and no outcome changes, because each run is recorded against the
/// instant it was owed at.
pub const MAX_CONTAINER_RUNS_PER_REQUEST: usize = 16;

/// How long a container whose program states no time of its own RUNS for before the
/// clock owes the pod the phase its containers' exit statuses decide.
///
/// The move out of `Running` is a clock-owed step like every other one of this service,
/// so it is owed a SPAN: a container RUNS for it, so it is the span of the moves this
/// service owes a resource nothing else is waiting on ([`UPDATE_COMPLETION_DELAY`])
/// rather than the shorter one of the moves a client drives a flow through
/// ([`super::kubernetes_objects::POD_START_DELAY`]) — a client reads the pod it has just
/// started and must find the
/// phase a pod whose containers are running is in, and nothing waits on the container's
/// program having finished. A program that states a time of its own
/// ([`ShellSession::slept`]) runs for that time instead, which is longer. The due
/// instant is stored on the pod; nothing sleeps for it.
pub const POD_CONTAINER_RUN_SPAN: Duration = UPDATE_COMPLETION_DELAY;

/// How many commands ONE container's program performs before the session performing it
/// gives up on it.
///
/// Read off the very configuration the session is built with
/// ([`container_session_config`]), because a program that spends the WHOLE of that budget
/// is one the session stopped rather than one that ended: a loop with no end of its own
/// ([`ContainerRun::is_unending`]). The two cannot drift, since there is one statement of
/// the configuration.
#[must_use]
fn container_command_budget() -> usize {
    container_session_config().bounds.commands
}

/// The configuration every session a container's program and a client's commands run in is
/// built with: how much of what they write is kept, and the bounds the work they do is held
/// to.
#[must_use]
fn container_session_config() -> SessionConfig {
    SessionConfig {
        output: Some(OutputLimits {
            lines: MAX_LOG_LINES_PER_CONTAINER,
            line_bytes: MAX_LOG_LINE_BYTES,
        }),
        ..SessionConfig::default()
    }
}

/// What ONE container's program did, or the fact that nothing was performed for it.
#[derive(Debug, Clone)]
pub enum ContainerRun {
    /// The declared vector WAS performed: the status it exited with and the time it
    /// stated it took.
    Performed {
        /// The status the program exited with, as the session performed it — the
        /// container's `state.terminated.exitCode`.
        status: i32,
        /// The time the program stated it took ([`ShellSession::slept`]), which is how
        /// long the container RAN for; zero for a program that stated none.
        slept: Duration,
        /// Whether the program has NO END OF ITS OWN: the session stopped performing it
        /// where its own command budget ran out ([`container_command_budget`]) rather
        /// than at a command the program ended with — a loop with no end, which is what
        /// a program driving load into a container is written as.
        ///
        /// Such a program is one the container is STILL performing for as long as it
        /// runs, which is what a reading of the work the cluster observed it do counts
        /// ([`super::kubernetes_container_usage`]).
        unending: bool,
    },
    /// NOTHING was performed for the container: it declared no vector at all, or one
    /// naming a program this emulator provides none of. No status and no output are
    /// claimed, because none was produced.
    NotPerformed,
    /// The container runs software AMAZON EKS itself ships, as a container of an
    /// add-on's own workload ([`super::kubernetes_workloads`]): it is not a program a
    /// caller declared, so there is no caller's vector to perform and none is
    /// performed.
    ///
    /// The node started it, and it keeps running: an add-on the control plane reports
    /// as installed is one whose workload runs in the cluster, so its pods are the
    /// pods of a running workload. No exit status is claimed for it, because its
    /// program has not ended — and nothing of its output is claimed either, because
    /// nothing of it was performed here.
    Shipped,
    /// The declared vector was performed and it STARTED A SERVER, which is a program that
    /// does not return ([`super::kubernetes_pod_servers`]): the container is running that
    /// server, so no exit status is claimed for it either, and the pod is one whose
    /// containers are running for as long as it holds the server.
    Serving {
        /// The server the container's program started, and what keeps it reachable at the
        /// pod's own address — dropped with this record, which is the server stopping.
        server: StartedServer,
    },
}

impl ContainerRun {
    /// The status the program exited with, and `None` for a container nothing was
    /// performed for — and for one whose program has NOT ENDED: software this emulator
    /// ships, and a server the container's own program started.
    #[must_use]
    pub fn exit_status(&self) -> Option<i32> {
        match self {
            Self::Performed { status, .. } => Some(*status),
            Self::NotPerformed | Self::Shipped | Self::Serving { .. } => None,
        }
    }

    /// Whether this container's program has NOT ENDED, which is what a container reported as
    /// still running is read off ([`super::kubernetes_objects`]): software Amazon EKS ships
    /// ([`Self::Shipped`]), and a SERVER the container's own program started
    /// ([`Self::Serving`]), which is a program that does not return.
    #[must_use]
    pub fn is_still_running(&self) -> bool {
        matches!(self, Self::Shipped | Self::Serving { .. })
    }

    /// The server this container is listening with, and `None` for a container that started
    /// none.
    #[must_use]
    pub fn server(&self) -> Option<&StartedServer> {
        match self {
            Self::Serving { server, .. } => Some(server),
            Self::Performed { .. } | Self::NotPerformed | Self::Shipped => None,
        }
    }

    /// The same server, to be PUBLISHED at the pod's address once this run is the pod's
    /// ([`StartedServer::listen`]).
    fn server_mut(&mut self) -> Option<&mut StartedServer> {
        match self {
            Self::Serving { server, .. } => Some(server),
            Self::Performed { .. } | Self::NotPerformed | Self::Shipped => None,
        }
    }

    /// The `state.terminated.reason` a container whose program exited `status` reports:
    /// the two reasons a container runtime words a terminated container with.
    #[must_use]
    pub fn terminated_reason(status: i32) -> &'static str {
        match status {
            EXIT_SUCCESS => TERMINATED_REASON_COMPLETED,
            _ => TERMINATED_REASON_ERROR,
        }
    }

    /// How long the container this run belongs to was running for, and no span at all
    /// for one that never ran and one that has not ended.
    #[must_use]
    pub fn ran_for(&self) -> Duration {
        match self {
            Self::Performed { slept, .. } => (*slept).max(POD_CONTAINER_RUN_SPAN),
            Self::NotPerformed | Self::Shipped | Self::Serving { .. } => Duration::ZERO,
        }
    }

    /// Whether the program of this container has NO END OF ITS OWN, so the container is
    /// still performing its work for as long as it runs: a loop the session stopped
    /// performing where its own command budget ran out, and the SERVER a program started,
    /// which is a program that does not return either.
    ///
    /// Read by the work a reading of this container's CPU counts
    /// ([`super::kubernetes_container_usage`]): work that is still being performed is
    /// reported at the rate it is running at, while work that is OVER falls out of the
    /// reading as the window moves past it.
    #[must_use]
    pub fn is_unending(&self) -> bool {
        match self {
            Self::Performed { unending, .. } => *unending,
            Self::Serving { .. } | Self::Shipped => true,
            Self::NotPerformed => false,
        }
    }
}

/// What the node's kubelet made of the PROGRAMS one pod's containers run.
///
/// Recorded on the pod when the node took it, so every later read of that pod — its
/// phase, its container statuses and its events — reports the same run.
#[derive(Debug, Clone, Default)]
pub struct PodRunRecord {
    /// What each container's program did, by container name, in the order the pod's spec
    /// declares them.
    pub containers: Vec<(String, ContainerRun)>,
    /// The node's LOG FILE for each container that wrote anything, by container name —
    /// what a read of the pod's `log` subresource answers
    /// ([`super::kubernetes_pod_logs`]) and what the cluster's log router delivers. A
    /// container that wrote nothing has no entry.
    pub output: Vec<(String, ContainerLogFile)>,
    /// The ENVIRONMENT each container was started with, by container name.
    ///
    /// A container's environment is bound ONCE, when the node creates the container: the
    /// values its `env` entries sourced from elsewhere are resolved then
    /// ([`super::kubernetes_container_sources`]), and a later change to the object one of
    /// them named does not reach the container that is already running — unlike a volume
    /// of that object, which the node keeps up to date. So what a command run inside the
    /// container is given is what was bound HERE, rather than what the same declarations
    /// would resolve to now.
    pub environments: Vec<(String, BTreeMap<String, String>)>,
    /// How many commands of WORK each container's own program performed, by container
    /// name.
    ///
    /// The work the node observed that container do when it started it, which is what a
    /// reading of its CPU usage counts ([`super::kubernetes_container_usage`]); a
    /// container nothing was performed for has no entry, and a command that only WAITED is
    /// not counted, because waiting consumes no CPU.
    pub commands: Vec<(String, usize)>,
    /// The FILES each container's program left in the container's own file system, by
    /// container name ([`container_file_system`]) — what the next command run inside that
    /// container reads.
    pub files: Vec<(String, BTreeMap<String, String>)>,
}

/// The log file a node keeps for ONE container: what it holds, as the bytes a read of it
/// answers.
///
/// The LINES rather than one text, because a read asks for a count of them
/// (`tailLines`) and each one is bounded on its own; and whether the last of them is
/// NEWLINE-TERMINATED, because a program that ended its output with a newline and one
/// that did not (`printf '%s'`) wrote different bytes, and the bytes are what a client
/// reads.
#[derive(Debug, Clone, Default)]
pub struct ContainerLogFile {
    /// The lines the file holds, in the order the container wrote them: standard output
    /// first and then standard error, which is what one log file of a container carries.
    pub lines: Vec<String>,
    /// Whether the last of those lines is newline-terminated.
    pub newline_terminated: bool,
}

impl PodRunRecord {
    /// PUBLISH the servers this pod's containers started at the pod's own `address`, in
    /// `addresses` — the register every workload of this emulator is reached through
    /// ([`super::kubernetes_pod_servers::StartedServer::listen`]).
    ///
    /// Called where the run is RECORDED on the pod, so the servers listening are the ones of
    /// the record the pod carries; what keeps each of them there is held on that record, so a
    /// pod that is given up leaves nothing listening behind it.
    pub fn listen(
        &mut self,
        address: Option<&str>,
        addresses: Option<&super::kubernetes_pod_servers::ServedAddresses>,
    ) {
        for (_, run) in &mut self.containers {
            if let Some(server) = run.server_mut() {
                server.listen(address, addresses);
            }
        }
    }

    /// What the container `name`'s program did, and `None` for a name this pod declares
    /// no container of.
    #[must_use]
    pub fn of(&self, name: &str) -> Option<&ContainerRun> {
        self.containers
            .iter()
            .find(|(held, _)| held == name)
            .map(|(_, run)| run)
    }

    /// The environment the container `name` was STARTED with, and `None` for a name this
    /// record holds none for ([`Self::environments`]).
    #[must_use]
    pub fn environment_of(&self, name: &str) -> Option<&BTreeMap<String, String>> {
        self.environments
            .iter()
            .find(|(held, _)| held == name)
            .map(|(_, variables)| variables)
    }

    /// The node's log file for the container `name`, and `None` for a container that wrote
    /// nothing — and for a name this pod declares no container of.
    #[must_use]
    pub fn wrote(&self, name: &str) -> Option<&ContainerLogFile> {
        self.output
            .iter()
            .find(|(held, _)| held == name)
            .map(|(_, file)| file)
    }

    /// Whether every container of the pod was STARTED, which is what decides whether the
    /// pod reaches the phase a pod whose containers are running is in at all.
    ///
    /// A pod with a container nothing was performed for has a container that was never
    /// created, so it is not a pod whose containers are running.
    #[must_use]
    pub fn every_container_started(&self) -> bool {
        !self.containers.is_empty()
            && self.containers.iter().all(|(_, run)| {
                matches!(
                    run,
                    ContainerRun::Performed { .. }
                        | ContainerRun::Shipped
                        | ContainerRun::Serving { .. }
                )
            })
    }

    /// How long the pod's containers run for: the longest of them, since the pod's own
    /// containers have all ended only once its last one has.
    #[must_use]
    pub fn ran_for(&self) -> Duration {
        self.containers
            .iter()
            .map(|(_, run)| run.ran_for())
            .max()
            .unwrap_or(POD_CONTAINER_RUN_SPAN)
    }

    /// The terminal `status.phase` this pod reaches under `restart_policy`, and `None`
    /// for a pod that reaches none.
    ///
    /// `Succeeded` is "all containers in the pod have terminated in success, and will not
    /// be restarted" and `Failed` "all containers in the pod have terminated, and at
    /// least one container has terminated in failure" — so the policy decides as much as
    /// the statuses do: "Always" starts every container that terminates again, and
    /// "OnFailure" starts one that terminated in failure again, so under neither does the
    /// pod reach a phase a terminated pod reports.
    ///
    /// A pod with a container that is still running reaches none either: a container
    /// running software Amazon EKS ships ([`ContainerRun::Shipped`]) has no exit
    /// status, so the pod's containers have not all terminated.
    #[must_use]
    pub fn terminal_phase(&self, restart_policy: &str) -> Option<&'static str> {
        let statuses: Vec<i32> = self
            .containers
            .iter()
            .filter_map(|(_, run)| run.exit_status())
            .collect();
        if statuses.is_empty() || statuses.len() != self.containers.len() {
            return None;
        }
        let failed = statuses.iter().any(|status| *status != EXIT_SUCCESS);
        match (failed, restart_policy) {
            (_, POD_RESTART_POLICY_ALWAYS) => None,
            (false, _) => Some(POD_PHASE_SUCCEEDED),
            (true, POD_RESTART_POLICY_NEVER) => Some(POD_PHASE_FAILED),
            // "OnFailure": the container that failed is started again, so the pod stays
            // one whose containers are running.
            (true, _) => None,
        }
    }
}

/// WHICH half of a container's argument vector its IMAGE supplies.
///
/// A container overrides the two halves of that vector INDEPENDENTLY: `command` is the
/// "entrypoint array" and "the container image's ENTRYPOINT is used if this is not
/// provided", while `args` are the "arguments to the entrypoint" and "the container image's
/// CMD is used if this is not provided" — so a container that names one half takes the
/// other from the image, and one that names a `command` runs that command with its own
/// `args` after it and nothing of the image's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImageHalf {
    /// Neither: the container named a `command`, so the whole vector is its own.
    Neither,
    /// Both halves: the container named neither `command` nor `args`, so it runs the
    /// program the image declares, whole.
    WholeProgram,
    /// The entry point alone: the container named `args` and no `command`, so those
    /// arguments replace the image's command and the image's entry point stands before
    /// them.
    EntryPoint,
}

/// One container of a pod, as the thing that is to be RUN: its name, the argument vector
/// it runs and the environment it runs with.
#[derive(Debug, Clone)]
struct ContainerProgram {
    /// The container's own name, which is what the outcome is recorded under.
    name: String,
    /// The IMAGE it runs, which is what declares its program when the container declares
    /// none ([`DueRun::with_image_programs`]).
    image: String,
    /// The argument vector it runs: `command` followed by `args`, as the container
    /// runtime exec's them — and `args` alone for a container that declares no `command`,
    /// which the image's own entry point goes before ([`DueRun::with_image_programs`]).
    /// Empty for a container that declares neither, and for a vector past this emulator's
    /// own ceilings.
    program: Vec<String>,
    /// WHICH half of the vector it runs comes from its IMAGE rather than from the container
    /// itself ([`ImageHalf`], [`DueRun::with_image_programs`]).
    image_half: ImageHalf,
    /// The environment variables the container declares, which are the environment its
    /// program is given.
    variables: BTreeMap<String, String>,
    /// The PROJECTED service account tokens this container mounts, as the pod's spec asks
    /// for them ([`super::kubernetes_container_aws_cli::projected_token_files`]): where
    /// each one is readable inside the container and what it is issued for.
    projected: Vec<ProjectedTokenFile>,
    /// Those tokens once the cluster has ISSUED them, as the `(path, token)` pairs the
    /// node's kubelet writes into the container's file system
    /// ([`DueRun::with_projected_tokens`]). Empty until they have been minted, and for a
    /// container that mounts none.
    tokens: Vec<(String, String)>,
    /// The persistent volumes this container MOUNTS: where each one is mounted and what
    /// it holds ([`super::kubernetes_persistent_volumes`]), read off the cluster's own
    /// objects while the store was held. What the program writes under a mount is kept
    /// on the volume rather than on the pod.
    mounts: Vec<ClaimMount>,
    /// The files the node MATERIALISED into this container out of the pod's own
    /// declarations: the values of a ConfigMap or downward API volume it mounts, readable
    /// at the path that mount makes them readable at
    /// ([`super::kubernetes_container_sources`]).
    materialized: Vec<MountedFile>,
}

/// The run one pod's containers are owed at `now`: what to run, and where to record it.
///
/// Written by hand rather than derived: it carries the EKS Auth plane this pod's projected
/// tokens are minted on and the in-process seam its containers' calls travel over, neither
/// of which renders — and the seam holds the emulator's own credentials, which go into no
/// log. What is diagnosable is which pod the run is for.
struct DueRun {
    /// The Region the cluster runs in, which is where a delivery of this pod's output is
    /// addressed when its configuration names no other.
    region: String,
    namespace: String,
    pod_name: String,
    pod_uid: String,
    /// The node that took the pod, which is the host its kubelet records events under.
    node: String,
    /// The instant the node took the pod, which is when its containers were started.
    at: SystemTime,
    containers: Vec<ContainerProgram>,
    /// Whether this pod is a pod of an Amazon EKS ADD-ON's own workload, whose
    /// containers run software Amazon EKS ships rather than a program a caller
    /// declared ([`ContainerRun::Shipped`]).
    shipped_software: bool,
    /// What this pod's containers RESOLVE names through: the resolver configuration the
    /// kubelet writes into each of them and the records the cluster's DNS answers out of,
    /// read off the cluster's objects while the store was held
    /// ([`super::kubernetes_cluster_dns`]).
    dns: PodDns,
    /// The HOSTNAME this pod's containers report, read off the pod's own record
    /// ([`super::kubernetes_pod_hostname`]): the program that answers it is installed in
    /// every container, and the name is in the environment each one runs with.
    hostname: PodHostname,
    /// Where a SERVER one of this pod's containers starts is reached: the pod's own address
    /// and the register this emulator's workloads publish one in, read off the pod and the
    /// engine while the store was held ([`super::kubernetes_pod_servers`]).
    serving: PodServing,
    /// What this pod's containers REACH inside the cluster: the routes its Services hold and
    /// the register the serving pods are published in, read off the cluster's objects and the
    /// engine while the store was held ([`super::kubernetes_container_http_client`]).
    network: PodNetwork,
    /// Where what this pod's containers write is DELIVERED, and `None` for a pod nothing
    /// delivers the output of — a pod that is not on Fargate capacity, and one on a cluster
    /// whose `aws-logging` ConfigMap configures no destination
    /// ([`super::kubernetes_fargate_logging`]).
    logs: Option<PodLogDestination>,
    /// The cluster this pod runs in, which is the cluster a pod identity exchange made
    /// from inside one of its containers is addressed to.
    cluster_name: String,
    /// WHO the projected tokens of this pod are issued for: the service account it runs
    /// as and the pod itself, read off the cluster's objects while the store was held.
    /// `None` for a pod whose service account this cluster holds no object for, which
    /// therefore has no identity to issue a token for.
    identity: Option<ProjectedIdentity>,
    /// The PLANE those tokens are minted on and the registry a redeemer of one reads,
    /// taken off the cluster's own plane while the store was held — the minting itself
    /// happens with no store of this service held
    /// ([`DueRun::with_projected_tokens`]).
    auth: Option<AuthPlane>,
    /// See [`DueRun::auth`].
    redeemers: Option<WebIdentityRedeemers>,
    /// The AWS CLI this pod's containers run, whose calls are signed as the credential
    /// each container's own variables resolve
    /// ([`super::kubernetes_container_aws_cli`]). `None` on a thread with no async
    /// runtime to drive such a call on, whose containers then get no such program at all.
    aws: Option<PodContainerAwsCli>,
}

/// See [`DueRun`]: the run prints which pod it is for and nothing it holds a handle to.
impl ::std::fmt::Debug for DueRun {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("DueRun")
            .field("region", &self.region)
            .field("cluster_name", &self.cluster_name)
            .field("namespace", &self.namespace)
            .field("pod_name", &self.pod_name)
            .field("pod_uid", &self.pod_uid)
            .field("node", &self.node)
            .field("containers", &self.containers.len())
            .finish_non_exhaustive()
    }
}

/// Where one pod's output goes: the destinations the cluster's log router is configured
/// with, and the Pod execution role the delivery is made as.
#[derive(Debug, Clone)]
struct PodLogDestination {
    /// `FargateProfile$podExecutionRoleArn` of the profile that selected the pod.
    pod_execution_role: String,
    outputs: Vec<CloudWatchOutput>,
}

impl DueRun {
    /// This run with the half of its argument vector each container takes from its IMAGE
    /// filled in ([`ImageHalf`]): the whole program for a container that declared neither
    /// half of one — "the container image's ENTRYPOINT is used if this is not provided"
    /// (`Container$command`) — and the entry point alone, before the container's own
    /// arguments, for one that declared `args` and no `command`. Both come from the
    /// registry that serves the image
    /// ([`super::kubernetes_image_pull::PullRegistries::image_declared_program`],
    /// [`super::kubernetes_image_pull::PullRegistries::image_declared_entry_point`]).
    ///
    /// A container whose image no registry of this emulator states a PROGRAM for is left
    /// with the empty vector it had: nothing here knows what it runs, so nothing is
    /// invented for it and it stays a container nothing was performed for. One that named
    /// its own arguments is not in that position — it named the words to run — so an image
    /// no entry point is known for puts nothing before them.
    ///
    /// The vector is held to the SAME ceilings a vector the manifest named is held to
    /// ([`MAX_PROGRAM_WORDS`], [`MAX_PROGRAM_WORD_BYTES`], applied by
    /// [`within_program_ceilings`]) — an image's configuration is a document a caller
    /// pushed, so what one of them can make this process run is bounded here and not by
    /// what that document says.
    ///
    /// Takes the registries' own stores, so it is called with NO store of this service
    /// held — which is why it happens between reading the due runs and performing them.
    fn with_image_programs(mut self, registries: &PullRegistries) -> Self {
        for container in &mut self.containers {
            match container.image_half {
                ImageHalf::Neither => {}
                ImageHalf::WholeProgram => {
                    if let Some(declared) =
                        registries.image_declared_program(&container.image, &self.region)
                    {
                        container.program = within_program_ceilings(declared);
                    }
                }
                ImageHalf::EntryPoint => {
                    // The arguments themselves were already held to the ceilings, so an
                    // empty vector here is one they were past: nothing is performed for
                    // such a container, and no entry point is put before nothing.
                    if container.program.is_empty() {
                        continue;
                    }
                    let mut program =
                        registries.image_declared_entry_point(&container.image, &self.region);
                    program.append(&mut container.program);
                    container.program = within_program_ceilings(program);
                }
            }
        }
        self
    }

    /// This run with the projected service account TOKENS its containers mount issued for
    /// the identity the pod runs as: what the node's kubelet writes into each container's
    /// file system before the program it holds is started.
    ///
    /// A pod whose service account this cluster holds no object for has no identity to
    /// issue a token for, and so does a container that mounts no such volume: each is left
    /// with the empty set it had, and a program reading that path finds no file — which is
    /// what a projected volume nothing projected into leaves behind.
    ///
    /// Takes the EKS Auth plane's own lock, so it is called with NO store of this service
    /// held — which is why it happens between reading the due runs and performing them.
    fn with_projected_tokens(mut self, now: SystemTime) -> Self {
        let Some(identity) = self.identity.clone() else {
            return self;
        };
        for container in &mut self.containers {
            if container.projected.is_empty() {
                continue;
            }
            container.tokens = container_aws_cli::minted_projected_tokens(
                self.auth.as_ref(),
                &self.cluster_name,
                self.redeemers.as_ref(),
                &identity,
                &container.projected,
                now,
            );
        }
        self
    }

    /// This pod's delivery of `written`, and `None` for a pod nothing delivers the output
    /// of ([`Self::logs`]).
    fn log_delivery(&self, written: Vec<ContainerOutput>) -> Option<PodLogDelivery> {
        let destination = self.logs.clone()?;
        Some(PodLogDelivery {
            region: self.region.clone(),
            namespace: self.namespace.clone(),
            pod_name: self.pod_name.clone(),
            pod_uid: self.pod_uid.clone(),
            pod_execution_role: destination.pod_execution_role,
            outputs: destination.outputs,
            containers: written,
            at: self.at,
        })
    }
}

/// What recording one pod's run came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunRecorded {
    /// This request's run is the one the pod now carries, so this request is the one that
    /// delivers what those containers wrote.
    Recorded,
    /// The pod already carried a run — another request performed its containers while this
    /// one was performing them — or it is no longer the pod this run was for, so the outcome
    /// already recorded is the one that stands and nothing more is owed for it here.
    AlreadyRun,
    /// This cluster's API plane is gone from the store: there is nothing left to record
    /// against.
    PlaneGone,
}

/// Perform the programs of every pod of the cluster keyed `key` whose containers the
/// clock already owes their start, recording each outcome and the events the kubelet
/// recorded for it — and delivering what those containers wrote to the destination the
/// cluster's log router is configured with ([`super::kubernetes_fargate_logging`]).
///
/// Performing a caller's own program is synchronous, CPU-BOUND work, so it is performed
/// OFF the request worker ([`::tokio::task::spawn_blocking`]) — one pod per hop, so the
/// worker serving the request is handed back between pods and the request's own deadline,
/// a health check and a shutdown all have an await point to land on while a program is
/// being performed. No store of this service is held across that hop either (see the
/// module docs), nor across the delivery that follows it.
///
/// Idempotent: a pod that already carries an outcome is left exactly as it was, so
/// running this again — which every later request does — changes nothing a caller sees,
/// and its output is delivered once, by the request whose run the pod carries.
pub async fn settle_due_runs(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    now: SystemTime,
) {
    // The router of this cluster, read and RELEASED: the delivery asks the other services'
    // stores and goes over the in-process callback, which is never done with this service's
    // lock held. The REGISTRIES come with it, because the program a container whose pod
    // declares none runs is the one its image declares, which those registries answer
    // ([`DueRun::with_image_programs`]) — also with no store of this service held.
    let (router, registries) = {
        let store = state.lock();
        match store.kubernetes_api.get(key) {
            Some(plane) => (
                Some(plane.fargate_logs.clone()),
                Some(plane.registry.clone()),
            ),
            None => (None, None),
        }
    };
    let mut due = due_runs(state, key, now);
    due.truncate(MAX_CONTAINER_RUNS_PER_REQUEST);
    for run in due {
        let run = match registries.as_ref() {
            Some(registries) => run.with_image_programs(registries),
            None => run,
        };
        let performed = ::tokio::task::spawn_blocking(move || {
            // The projected service account tokens this pod's containers mount, ISSUED:
            // the kubelet writes them into each container before it starts the program it
            // holds, so an AWS SDK in that container reads a real token at the path the
            // pod's own variables name. Minting SIGNS each token and takes the EKS Auth
            // plane's lock, which is CPU-bound work with no await point in it — so it
            // happens on this blocking hop beside the programs rather than on the request
            // worker, and never while this service's store is held.
            let run = run.with_projected_tokens(now);
            let outcome = attempt(&run);
            (run, outcome)
        })
        .await;
        // A fault of this process rather than of the request — the work could not be
        // performed at all — so nothing is recorded for it and the next request attempts
        // it again.
        let Ok((run, (record, events, written, left))) = performed else {
            return;
        };
        match record_run(state, key, &run, record, events, left) {
            RunRecorded::Recorded => {}
            RunRecorded::AlreadyRun => continue,
            RunRecorded::PlaneGone => return,
        }
        // The lines those containers wrote, delivered as the pod's own log router delivers
        // them — once, by the request that recorded the run above.
        if let (Some(router), Some(delivery)) = (router.as_ref(), run.log_delivery(written)) {
            router.deliver(&delivery).await;
        }
    }
}

/// Record what one pod's containers did, and the events its node's kubelet recorded.
///
/// The record this request performed is the pod's only if the pod is still there and carries
/// none: a pod whose containers another request performed while this one was performing them
/// keeps THAT outcome ([`RunRecorded::AlreadyRun`]), and this one's is given up — which is also
/// what stops the server it started, because the handle that keeps one listening is taken only
/// for the record that stands ([`StartedServer::listen`]).
fn record_run(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    run: &DueRun,
    record: PodRunRecord,
    events: Vec<EventObject>,
    written_volumes: Vec<WrittenVolume>,
) -> RunRecorded {
    let mut store = state.lock();
    let Some(plane) = store.kubernetes_api.get_mut(key) else {
        return RunRecorded::PlaneGone;
    };
    // The register a server of this cluster's pods is published in, taken before the pod is
    // borrowed to record the run against it.
    let addresses = plane.serving.clone();
    let Some(pod) = plane
        .objects
        .namespaces
        .get_mut(&run.namespace)
        .and_then(|namespace| namespace.pods.get_mut(&run.pod_name))
    else {
        return RunRecorded::AlreadyRun;
    };
    // The pod may have been read — and its containers run — by another request while this
    // one was performing them; the outcome already recorded is the one that stands.
    if pod.run.is_some() || pod.uid != run.pod_uid {
        return RunRecorded::AlreadyRun;
    }
    let address = pod.address.as_ref().map(|held| held.address.clone());
    // The WORK the node observed those containers do, recorded against the instant their
    // programs were performed at — the instant the clock owed their start, so every caller
    // reads the same work ([`super::kubernetes_container_usage`]).
    //
    // Over the span each program RAN for ([`ContainerRun::ran_for`]), because that is how
    // long the container was observed performing that work: a program that waits between
    // its commands spends its CPU time across the whole of that span, so a reading counts
    // the part of it its own window covers rather than the whole of it.
    //
    // And whether that run is STILL being performed ([`ContainerRun::is_unending`]): a
    // program with no end of its own is one the container goes on performing for as long
    // as it runs, so a reading reports it at the rate it is running at rather than letting
    // it fall out of the window.
    let performed_at = pod.concludes_at.unwrap_or_else(SystemTime::now);
    for (container, commands) in &record.commands {
        let held = record.of(container);
        let unending = held.is_some_and(ContainerRun::is_unending);
        let over = held.map_or(Duration::ZERO, ContainerRun::ran_for);
        pod.work
            .performed_work(container, performed_at, over, unending, *commands);
    }
    // And the FILES each of them left in the container's own file system, held on the pod
    // so the next command run inside that container reads them
    // ([`super::kubernetes_objects::PodObject::container_files`]). A container that holds
    // none keeps no entry, so the pod's record follows those files in both directions.
    for (container, files) in &record.files {
        match files.is_empty() {
            true => {
                pod.container_files.remove(container);
            }
            false => {
                pod.container_files
                    .insert(container.clone(), files.clone());
            }
        }
    }
    pod.run = Some(record);
    // The servers this pod's containers started are LISTENING at the pod's own address, now
    // that this record is the pod's: what keeps each of them there is held on the record, so a
    // pod that is given up leaves nothing listening behind it.
    if let Some(held) = pod.run.as_mut() {
        held.listen(address.as_deref(), addresses.as_ref());
    }
    for event in events {
        plane.objects.record_event(&run.namespace, event);
    }
    // What those containers left on the volumes they mounted, stored on the VOLUMES: the
    // files are the volume's own, so the next pod that mounts the same claim reads them
    // ([`super::kubernetes_persistent_volumes`]).
    plane.objects.store_volume_writes(written_volumes);
    RunRecorded::Recorded
}

/// The pods of that cluster whose containers are owed their start at `now` and whose
/// kubelet has not run them yet — at most [`MAX_CONTAINER_RUNS_PER_REQUEST`] of them, the
/// rest staying due for the next request.
///
/// A pod whose image the registry REFUSED is not one of them: its containers were never
/// created, so there is no program of theirs to perform
/// ([`super::kubernetes_image_pull`]). Neither is a pod whose pull has not been made yet
/// — the image is fetched before the container is created, so the order is the kubelet's.
/// [`next_due_pod_step`] states the same reading as an INSTANT, which is what the clock
/// that settles these steps with nobody looking waits for.
fn due_runs(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    now: SystemTime,
) -> Vec<DueRun> {
    let store = state.lock();
    let Some(plane) = store.kubernetes_api.get(key) else {
        return Vec::new();
    };
    // The destinations this cluster's log router is configured with, read ONCE per pass:
    // one ConfigMap configures the router of the whole cluster.
    let outputs = plane
        .objects
        .namespaces
        .get(fargate_logging::OBSERVABILITY_NAMESPACE)
        .and_then(|held| held.config_maps.get(fargate_logging::LOGGING_CONFIG_MAP))
        .map(|configuration| fargate_logging::cloudwatch_outputs(&configuration.data))
        .unwrap_or_default();
    let mut due = Vec::new();
    for (namespace, held) in &plane.objects.namespaces {
        for (pod_name, pod) in &held.pods {
            if due.len() >= MAX_CONTAINER_RUNS_PER_REQUEST {
                return due;
            }
            if pod.run.is_some() {
                continue;
            }
            match &pod.pull {
                Some(pull) if pull.stopped_the_pod() => continue,
                Some(_) => {}
                None => continue,
            }
            let Some(at) = pod.concludes_at.filter(|at| now >= *at) else {
                continue;
            };
            let Some(node) = pod.node_name.clone() else {
                continue;
            };
            // The persistent volumes this pod mounts, and what each of them holds. A
            // pod whose claims are not all BOUND yet has no storage to mount, so the
            // kubelet has not created its containers: it stays due and is run once the
            // cluster has bound them ([`super::kubernetes_persistent_volumes`]).
            let Some(mounts) = plane.objects.pod_claim_mounts(namespace, &pod.spec) else {
                continue;
            };
            // ONLY a pod on Fargate capacity has a log router beside it, and the role the
            // delivery is made as is the Pod execution role of the profile that selected
            // it — which is the role that capacity was provisioned under.
            let logs = plane
                .objects
                .fargate_nodes
                .values()
                .find(|fargate| {
                    fargate.namespace == *namespace
                        && fargate.pod_name == *pod_name
                        && fargate.pod_uid == pod.uid
                })
                .filter(|_| !outputs.is_empty())
                .map(|fargate| PodLogDestination {
                    pod_execution_role: fargate.pod_execution_role.clone(),
                    outputs: outputs.clone(),
                });
            due.push(DueRun {
                region: key.0.clone(),
                namespace: namespace.clone(),
                pod_name: pod_name.clone(),
                pod_uid: pod.uid.clone(),
                node,
                at,
                containers: pod_container_programs(
                    &pod.spec,
                    &mounts,
                    &ContainerSources::of(held, namespace, pod_name, pod),
                ),
                // A pod of an add-on's own workload runs software Amazon EKS ships,
                // not a program a caller declared.
                shipped_software: plane
                    .objects
                    .pod_runs_shipped_software(namespace, pod_name),
                dns: PodDns::of(&plane.objects, namespace, &pod.spec),
                // The name this pod's containers report as their own, which is the pod's
                // own name unless its spec states another.
                hostname: PodHostname::of(namespace, pod_name, &pod.spec),
                // Where a server this pod's containers start is reached: the address the
                // cluster's networking plugin gave the pod, which is the address a client of
                // this cluster's workloads reaches it at.
                serving: PodServing::new(
                    pod.address.as_ref().map(|held| held.address.clone()),
                ),
                // What this pod's containers reach inside the cluster: the Services of this
                // cluster carry a request to the pods standing ready behind them, and the
                // servers those pods run are the ones published in that register.
                network: PodNetwork::of(
                    &plane.objects,
                    PodDns::of(&plane.objects, namespace, &pod.spec),
                    plane.serving.clone(),
                ),
                logs,
                cluster_name: key.1.clone(),
                // WHO the projected tokens of this pod are issued for: the account the pod
                // runs as, as the stored object of that name resolves it — the uid a token's
                // own claim carries beside the name. A pod whose account this cluster holds
                // no object for has no identity to issue one for.
                identity: held
                    .service_accounts
                    .get(&pod.service_account_name)
                    .map(|account| ProjectedIdentity {
                        namespace: namespace.clone(),
                        service_account: pod.service_account_name.clone(),
                        service_account_uid: account.uid.clone(),
                        pod_name: pod_name.clone(),
                        pod_uid: pod.uid.clone(),
                    }),
                auth: plane.auth.clone(),
                redeemers: plane.web_identity.clone(),
                // The AWS CLI this pod's containers run, reaching the account's services
                // over the same in-process callback every other cross-service call of this
                // cluster's data plane goes over.
                aws: PodContainerAwsCli::new(
                    plane.callback.clone(),
                    &key.0,
                    &key.1,
                    pod_name,
                ),
            });
        }
    }
    due
}

/// The EARLIEST instant at which a pod of `objects` is owed a step of its own clock — its
/// image pull or its containers' start — and `None` when no pod of the cluster is owed one.
///
/// The same reading [`due_runs`] and
/// [`super::kubernetes_image_pull::settle_due_pulls`] take of which pods are still owed
/// something, answered as the instant the next of those steps falls due: a pod the node has
/// taken is owed its pull, and once that pull was served its containers are owed their
/// start, while a pod whose pull the registry refused is owed nothing more and neither is
/// one whose containers have run.
///
/// It is what the clock of a cluster's pods waits for
/// ([`super::kubernetes_api::drive_pod_clock`]), so the steps a pod is owed are taken whether
/// or not a client looks again — a pod's containers run on AWS because the pod was admitted,
/// not because somebody read it.
#[must_use]
pub fn next_due_pod_step(objects: &ClusterObjects) -> Option<SystemTime> {
    objects
        .namespaces
        .values()
        .flat_map(|held| held.pods.values())
        .filter(|pod| pod.node_name.is_some())
        .filter(|pod| match &pod.pull {
            // The pull itself is still owed.
            None => true,
            // A pull the registry refused leaves the pod's containers uncreated, so nothing
            // more of this pod is owed.
            Some(pull) if pull.stopped_the_pod() => false,
            // The images are there: the containers' start is owed until it has been made.
            Some(_) => pod.run.is_none(),
        })
        .filter_map(|pod| pod.concludes_at)
        .min()
}

/// The containers an admitted pod's spec declares, as the programs they run — in the
/// pod's own order, which is the order the kubelet starts them in, and at most
/// [`MAX_CONTAINERS_PERFORMED_PER_POD`] of them.
fn pod_container_programs(
    spec: &::serde_json::Value,
    mounts: &[ClaimMount],
    sources: &ContainerSources,
) -> Vec<ContainerProgram> {
    spec.get("containers")
        .and_then(::serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .take(MAX_CONTAINERS_PERFORMED_PER_POD)
        .map(|container| {
            let name = container
                .get("name")
                .and_then(::serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string();
            ContainerProgram {
                image: container
                    .get("image")
                    .and_then(::serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                program: declared_program(container),
                image_half: image_half(container),
                // The environment the node gives it: what the container declares, with the
                // value every entry it sourced from elsewhere holds
                // ([`super::kubernetes_container_sources`]).
                variables: sources.variables(container),
                // The files the node materialises into it out of the pod's own
                // declarations, readable before the program it holds is started.
                materialized: sources.mounted_files(spec, container),
                // The projected service account tokens this container mounts, as the pod's
                // own volumes ask for them: a source naming no lifetime of its own is
                // projected for the window this service's API server issues such a token
                // for.
                projected: container_aws_cli::projected_token_files(
                    spec,
                    container,
                    Duration::from_secs(super::kubernetes_pod_identity::PROJECTED_TOKEN_SECONDS),
                ),
                tokens: Vec::new(),
                // The volumes THIS container mounts, out of the pod's: one container of
                // a pod can mount a claim another does not.
                mounts: mounts
                    .iter()
                    .filter(|mount| mount.container == name)
                    .cloned()
                    .collect(),
                name,
            }
        })
        .collect()
}

/// WHICH half of its argument vector the container `container` takes from its IMAGE
/// ([`ImageHalf`]): both halves for one that declares neither `command` nor `args`, the
/// entry point alone for one that declares `args` and no `command`, and neither for one
/// that declares a `command` of its own.
fn image_half(container: &::serde_json::Value) -> ImageHalf {
    let declares = |member: &str| -> bool {
        container
            .get(member)
            .and_then(::serde_json::Value::as_array)
            .is_some_and(|declared| !declared.is_empty())
    };
    match (declares("command"), declares("args")) {
        (true, _) => ImageHalf::Neither,
        (false, true) => ImageHalf::EntryPoint,
        (false, false) => ImageHalf::WholeProgram,
    }
}

/// The argument vector a container runs, as far as the container itself states it: its
/// `command` ("entrypoint array") followed by its `args` ("arguments to the entrypoint"),
/// which is the order the container runtime exec's them in.
///
/// A container that declares no `command` states only the SECOND half, so what comes back is
/// its `args` alone and the image's own entry point goes before them
/// ([`DueRun::with_image_programs`]). Empty when it declares neither — a container running
/// the program its IMAGE declares, which the registry serving that image answers for — and
/// empty too for a vector past this emulator's own ceilings ([`MAX_PROGRAM_WORDS`],
/// [`MAX_PROGRAM_WORD_BYTES`]).
pub(super) fn declared_program(container: &::serde_json::Value) -> Vec<String> {
    let words = |member: &str| -> Vec<String> {
        container
            .get(member)
            .and_then(::serde_json::Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(::serde_json::Value::as_str)
            .take(MAX_PROGRAM_WORDS.saturating_add(1))
            .map(str::to_string)
            .collect()
    };
    let mut program = words("command");
    program.extend(words("args"));
    within_program_ceilings(program)
}

/// `program` when it is within this emulator's own ceilings on an argument vector, and the
/// EMPTY vector when it is not ([`MAX_PROGRAM_WORDS`], [`MAX_PROGRAM_WORD_BYTES`]).
///
/// The ONE place those ceilings are applied, so a vector reaches the session through them
/// whichever side it came from: the manifest's own `command`/`args`, and the program an
/// image's configuration declares — a document a caller pushed to a registry, so a vector
/// past them names no program at all rather than one this process is made to carry.
pub(super) fn within_program_ceilings(program: Vec<String>) -> Vec<String> {
    if program.len() > MAX_PROGRAM_WORDS
        || program
            .iter()
            .any(|word| word.len() > MAX_PROGRAM_WORD_BYTES)
    {
        return Vec::new();
    }
    program
}

/// What the pod's own ENVIRONMENT puts inside one of its containers, beside the shell's own
/// catalog: the resolver the kubelet configured it with
/// ([`super::kubernetes_cluster_dns`]), where a SERVER its program starts is reached
/// ([`super::kubernetes_pod_servers`]), the name the pod's containers report as their own
/// ([`super::kubernetes_pod_hostname`]) and what they reach inside the cluster
/// ([`super::kubernetes_container_http_client`]).
///
/// Carried as one value rather than as a parameter each, because they are one thing: what the
/// node put in the container for the program it is about to start. Every one of them is a
/// SNAPSHOT read off the cluster while the store was held, so performing the program takes no
/// lock of this service.
#[derive(Debug, Clone, Copy)]
pub struct PodEnvironment<'a> {
    pub dns: &'a PodDns,
    pub serving: &'a PodServing,
    pub hostname: &'a PodHostname,
    pub network: &'a PodNetwork,
}

/// What the STORAGE of one container holds for a program that runs in it: the volumes the
/// pod mounts into it, the files the node materialised there out of the cluster's own
/// objects, and the container's own file system.
///
/// Carried as one value rather than as a parameter each, because they are one thing: the
/// files a program finds in the container it runs in. Every one of them is a SNAPSHOT read
/// off the cluster while the store was held, so performing the program takes no lock of
/// this service.
#[derive(Debug, Clone, Copy)]
pub struct ContainerStorage<'a> {
    /// The persistent volumes the container mounts and what each one holds
    /// ([`super::kubernetes_persistent_volumes`]).
    pub mounts: &'a [ClaimMount],
    /// The files the node MATERIALISED into the container out of the pod's own
    /// declarations ([`super::kubernetes_container_sources`]).
    pub materialized: &'a [MountedFile],
    /// The files the container's OWN file system holds
    /// ([`super::kubernetes_objects::PodObject::container_files`]).
    pub held: &'a BTreeMap<String, String>,
}

/// The command name the session would be given for `program`, when that name is one the
/// session's catalog performs — and `None` for a vector naming a program it provides none
/// for, which is a program nothing starts.
///
/// A container's command names its program by path (`/bin/sh`) and the catalog names a
/// utility by the name `PATH` resolution would find it under, so the final path component
/// is the command name. The catalog is the session's own: its built-in utilities, the
/// text filters it performs, and the file utilities a session working over a tree
/// provides (which is how `sh -c` is performed) — beside the programs the pod's own
/// ENVIRONMENT installs into the container ([`PodEnvironment`]): the resolver a pod with
/// cluster DNS runs ([`super::kubernetes_cluster_dns`]), the static web SERVERS a
/// container's command starts ([`super::kubernetes_pod_servers`]), the HTTP clients it
/// fetches the cluster's own Services with
/// ([`super::kubernetes_container_http_client`]) and the AWS CLI a container reaches the
/// account's services with ([`super::kubernetes_container_aws_cli`]).
#[must_use]
pub fn performable_program<'a>(
    program: &'a [String],
    environment: PodEnvironment<'_>,
) -> Option<&'a str> {
    let executable = program.first()?;
    let name = executable.rsplit('/').next().unwrap_or(executable);
    let performed = BUILT_IN_COMMANDS.contains(&name)
        || VOLUME_COMMANDS.contains(&name)
        || ::service_common::posix_shell_text_filters::TEXT_FILTER_COMMANDS.contains(&name)
        || environment.dns.performs(name)
        || container_aws_cli::is_the_aws_cli(name)
        || environment.hostname.performs(name)
        || environment.network.performs(name)
        || kubernetes_pod_servers::starts_a_server(program);
    performed.then_some(name)
}

/// Perform `program` — a container's argument vector — and report what it did, or that
/// nothing was performed for it, beside the LINES it wrote.
///
/// Pure computation over the caller's own words: the session starts no process, opens no
/// host file and reaches no network, and the work it performs is bounded by that
/// session's own bounds.
///
/// The lines are always kept, because the node keeps a log file for every container it
/// starts and that file is what a client reads back ([`super::kubernetes_pod_logs`]) and
/// what the cluster's log router delivers. What one container's file holds is bounded by
/// [`MAX_LOG_LINES_PER_CONTAINER`] and [`MAX_LOG_LINE_BYTES`], and what one POD's
/// containers hold together by [`MAX_LOG_BYTES_PER_POD`], applied as the outcome is
/// recorded ([`within_pod_log_budget`]).
///
/// A program that STARTED A SERVER did not return ([`super::kubernetes_pod_servers`]): the
/// container is running that server, so the outcome is [`ContainerRun::Serving`] rather than
/// an exit status, and what the program wrote before starting it is the log file it left.
///
/// `mounts` are the PERSISTENT VOLUMES this container mounts: the files each one holds are
/// put in the session's tree under the directory it is mounted at, so the program reads what
/// the pods before it wrote, and what it leaves there is answered back
/// ([`WrittenVolume`]) for the volume to keep. A mount the container declared READ-ONLY
/// keeps nothing: the volume is not written through it.
///
/// `pod` is what the pod's own environment put in the container ([`PodEnvironment`]): the
/// resolver it looks names up through, where a server its program starts is reached, the name
/// it reports as its own and what it reaches inside the cluster.
///
/// `aws` is what the node's kubelet put in the container to reach AWS with
/// ([`ContainerAwsDelivery`]): the projected service account tokens it wrote into the
/// container's file system, and the AWS CLI the program's own calls are made with.
#[must_use]
pub fn run_declared_program(
    program: &[String],
    variables: &BTreeMap<String, String>,
    pod: PodEnvironment<'_>,
    aws: ContainerAwsDelivery<'_>,
    storage: ContainerStorage<'_>,
) -> (
    ContainerRun,
    ContainerLogFile,
    Vec<WrittenVolume>,
    usize,
    BTreeMap<String, String>,
) {
    let Some(line) = command_line(program, pod) else {
        return (
            ContainerRun::NotPerformed,
            ContainerLogFile::default(),
            Vec::new(),
            0,
            storage.held.clone(),
        );
    };
    // What this container STARTED is recorded where both the session and this function
    // reach it, because a server does not return and the kubelet has to report the
    // container that is running it.
    let started: Arc<Mutex<Vec<StartedServer>>> = Arc::new(Mutex::new(Vec::new()));
    // What the node keeps for the container is ONE log file carrying both of its
    // descriptors in the order it wrote them, so the session is told that its caller's
    // API is one stream.
    let mut session = container_session(variables, pod, aws, storage, &started)
        .reporting_one_stream();
    let status = session.run(&line);
    // An `exit` the program performed is the status it ended with, the way a shell takes
    // it.
    let status = session.exit_status().unwrap_or(status);
    // Standard ERROR is kept beside standard output, IN THE ORDER the program wrote them:
    // the log file the node keeps for a container carries both of its descriptors, so a
    // client reading it sees a diagnostic where the program wrote it rather than after
    // everything else ([`ShellSession::reporting_one_stream`]). The one stream is held to
    // the per-container line ceiling, which bounds what is KEPT.
    let mut written: Vec<String> = session.output().to_vec();
    // Whether the file's last byte is a newline is the last write's answer, which that one
    // stream carries.
    let newline_terminated = session.output_ends_with_newline();
    let truncated = written.len() > MAX_LOG_LINES_PER_CONTAINER;
    written.truncate(MAX_LOG_LINES_PER_CONTAINER);
    // The SERVER this container's program started, if it started one: such a program does not
    // return, so the container is running it rather than having exited with a status.
    let server = started
        .lock()
        .ok()
        .and_then(|mut started| started.pop());
    let outcome = match server {
        Some(server) => ContainerRun::Serving { server },
        None => ContainerRun::Performed {
            status,
            slept: session.slept(),
            // A program that spent the WHOLE of the session's command budget did not end:
            // the session stopped performing it, so the container goes on performing it
            // for as long as it runs.
            unending: session.performed_commands() >= container_command_budget(),
        },
    };
    // What the program LEFT on each volume it mounted, taken off the session's tree
    // before it is dropped: the files under the mount point, by their path under it.
    let left = volume_writes(&session, storage.mounts);
    // ... and what it left in the container's OWN file system, which the next command run
    // inside that container reads.
    let files = container_file_system(&session, storage, aws);
    (
        outcome,
        ContainerLogFile {
            lines: written,
            // A file that holds only the leading lines of what the container wrote ends at
            // the end of a line, whatever the write that was cut off ended with.
            newline_terminated: newline_terminated || truncated,
        },
        left,
        // The WORK the program did, which is what a reading of this container's CPU usage
        // counts ([`super::kubernetes_container_usage`]): the commands it performed MINUS
        // the ones that only WAITED, because a program that waits consumes no CPU at all.
        session
            .performed_commands()
            .saturating_sub(session.waited_commands()),
        files,
    )
}

/// The COMMAND LINE the session is given for the argument vector `program`, and `None`
/// for a vector naming a program the container's session provides none of
/// ([`performable_program`]) — which is a program nothing starts.
///
/// The ONE place a vector becomes a line, so a container's own declared program and a
/// command a client runs inside that container are quoted alike: each word stays one
/// word, whatever blanks or metacharacters it carries.
#[must_use]
fn command_line(program: &[String], pod: PodEnvironment<'_>) -> Option<String> {
    let name = performable_program(program, pod)?;
    let mut words: Vec<&str> = vec![name];
    words.extend(program.iter().skip(1).map(String::as_str));
    Some(::shell_words::join(words))
}

/// The SESSION a program of one container of a pod runs in: the container's own
/// environment, its storage, the programs the pod's environment installs in it and the
/// tokens the node's kubelet wrote into it.
///
/// The ONE construction of that session, so the program a container's manifest declares
/// and a command a client runs inside the same container run in the same container: the
/// same variables, the same files and the same catalog. What the caller chooses is only
/// how it reads the program's two descriptors — a container's LOG FILE is one stream
/// ([`ShellSession::reporting_one_stream`]), while a client running a command reads the
/// two apart.
///
/// `started` is where a SERVER the program starts is recorded, because such a program
/// does not return and the caller has to report what is running.
fn container_session(
    variables: &BTreeMap<String, String>,
    pod: PodEnvironment<'_>,
    aws: ContainerAwsDelivery<'_>,
    storage: ContainerStorage<'_>,
    started: &Arc<Mutex<Vec<StartedServer>>>,
) -> ShellSession {
    let config = container_session_config();
    // A container has storage of its own — its writable layer and the volumes the pod
    // mounts into it — so the session performs the file utilities over its own tree,
    // which is also what makes `sh -c` a program it can run.
    //
    // The environment it runs with is the container's own, with the HOSTNAME the kubelet
    // writes into every container of the pod beside it — a variable the container
    // declared itself is left as the manifest declared it.
    let mut environment = variables.clone();
    let (variable, value) = pod.hostname.variable();
    environment.entry(variable).or_insert(value);
    let mut session = ShellSession::new(environment, config).with_file_utilities();
    // What the container's OWN file system holds: the files its program and the commands a
    // client has run inside it left there
    // ([`super::kubernetes_objects::PodObject::container_files`]). They are put in the tree
    // FIRST, so what the node writes into the container below — a volume's own files, a
    // materialised declaration, a projected token — stands where both name one path.
    for (path, contents) in storage.held {
        let _ = session.put_file(path, contents);
    }
    // What the volumes the pod mounts into this container HOLD, put in that tree at the
    // path each one is mounted at: the files are the volume's own
    // ([`super::kubernetes_persistent_volumes`]), so a program reads what the pod before
    // it left on the same claim.
    for mount in storage.mounts {
        for (path, contents) in &mount.files {
            let _ = session.put_file(&mounted_path(&mount.mount_path, path), contents);
        }
    }
    // What the pod's own ENVIRONMENT installs into the container, beside the shell's catalog:
    // the static web SERVERS a container's command starts
    // ([`super::kubernetes_pod_servers`]) and the resolver the kubelet configured it with
    // ([`super::kubernetes_cluster_dns`]) — a pod this emulator states no resolver
    // configuration for gets the servers alone.
    let servers = pod.serving.programs(Arc::clone(started));
    // The program that answers the pod's own hostname, which every container of a pod has.
    let programs =
        ::service_common::posix_shell_session::layered(servers, pod.hostname.programs());
    let programs = match pod.dns.programs() {
        Some(resolver) => ::service_common::posix_shell_session::layered(programs, resolver),
        None => programs,
    };
    // ... the HTTP client the container FETCHES with, which reaches the Services and the pods
    // of this cluster ([`super::kubernetes_container_http_client`]).
    let programs =
        ::service_common::posix_shell_session::layered(programs, pod.network.programs());
    // ... and the AWS CLI, whose calls are signed as the credential this container's own
    // variables resolve ([`super::kubernetes_container_aws_cli`]). It is asked LAST, so a
    // name the pod's own environment already provides stays that program's.
    let programs = match aws.cli {
        Some(cli) => ::service_common::posix_shell_session::layered(programs, cli.programs()),
        None => programs,
    };
    session = session.with_environment_programs(programs);
    if let Some(written) = pod.dns.resolv_conf() {
        let _ = session.put_file(RESOLV_CONF_PATH, &written);
    }
    // The projected service account tokens the node's kubelet wrote into this container,
    // readable at the paths the pod's own volume mounts make them readable at — which is
    // what the credential-delivery variables the admission wrote point at.
    for (path, token) in aws.tokens {
        let _ = session.put_file(path, token);
    }
    // ... and the rest of what the node MATERIALISED into it out of the pod's declarations:
    // the values of a ConfigMap or downward API volume it mounts, at the path that mount
    // makes each of them readable at ([`super::kubernetes_container_sources`]).
    for file in storage.materialized {
        let _ = session.put_file(&file.path, &file.contents);
    }
    session
}

/// What ONE command a client ran INSIDE a container wrote and what it came to.
///
/// The two descriptors are carried APART, as the bytes each one holds: a client running
/// a command reads them as two streams of its own, unlike the node's log file, which is
/// one stream carrying both ([`ContainerLogFile`]).
#[derive(Debug, Clone, Default)]
pub struct ContainerCommand {
    pub standard_output: Vec<u8>,
    pub standard_error: Vec<u8>,
    /// The status the command exited with, and `None` for a command the container's
    /// session provides no program for — nothing ran, so no status is claimed.
    pub status: Option<i32>,
    /// How many commands of WORK it performed inside the container, which is work the
    /// container really did ([`super::kubernetes_container_usage`]): a client drives load
    /// into a workload by running commands inside its containers, and this is what the
    /// cluster observes of that load. A command that only WAITED is not one of them,
    /// because waiting consumes no CPU.
    pub performed_commands: usize,
}

/// Run `program` inside a container of a pod whose containers the node has already
/// started — the command a client runs through the pod's `exec` subresource
/// ([`super::kubernetes_pod_exec`]) — and answer what it wrote on each descriptor,
/// beside what it LEFT on the volumes that container mounts.
///
/// The same session the container's own program ran in ([`container_session`]): the
/// container's variables, its storage, the programs its pod's environment installs and
/// the projected tokens its node wrote into it — so a command run inside the container
/// reaches exactly what that container reaches, and `aws` or a cluster Service resolve
/// there exactly as they do for the container's own program.
///
/// `input` is the command's STANDARD INPUT, for a client that sends any; a command run
/// without one reads nothing.
///
/// Pure computation over the caller's own words, like every other program this service
/// performs: the session starts no process, opens no host file and reaches no network,
/// and the work it performs is bounded by that session's own bounds.
#[must_use]
pub fn run_command(
    program: &[String],
    variables: &BTreeMap<String, String>,
    pod: PodEnvironment<'_>,
    aws: ContainerAwsDelivery<'_>,
    storage: ContainerStorage<'_>,
    input: Option<String>,
) -> (
    ContainerCommand,
    Vec<WrittenVolume>,
    BTreeMap<String, String>,
) {
    let Some(line) = command_line(program, pod) else {
        return (
            ContainerCommand::default(),
            Vec::new(),
            storage.held.clone(),
        );
    };
    let started: Arc<Mutex<Vec<StartedServer>>> = Arc::new(Mutex::new(Vec::new()));
    let mut session = container_session(variables, pod, aws, storage, &started)
        .reporting_both_streams();
    if let Some(input) = input {
        session = session.with_standard_input(input);
    }
    let status = session.run(&line);
    // An `exit` the command performed is the status it ended with, the way a shell takes
    // it.
    let status = session.exit_status().unwrap_or(status);
    let command = ContainerCommand {
        standard_output: written_bytes(session.output(), session.output_ends_with_newline()),
        standard_error: written_bytes(session.errors(), session.errors_end_with_newline()),
        status: Some(status),
        performed_commands: session
            .performed_commands()
            .saturating_sub(session.waited_commands()),
    };
    (
        command,
        volume_writes(&session, storage.mounts),
        container_file_system(&session, storage, aws),
    )
}

/// The lines a program wrote as the BYTES of that descriptor: each line as it was
/// written, ended the way the program ended it — a program whose last write carried no
/// newline (`printf '%s' value`) wrote none, and the bytes are what a client reads.
#[must_use]
pub(super) fn written_bytes(lines: &[String], newline_terminated: bool) -> Vec<u8> {
    let mut written = String::new();
    for (at, line) in lines.iter().enumerate() {
        written.push_str(line);
        if at + 1 < lines.len() || newline_terminated {
            written.push('\n');
        }
    }
    written.into_bytes()
}

/// How many files ONE container's own writable file system holds, and how many bytes
/// those files hold together.
///
/// EMULATOR ceilings, under the rule every bound of this data plane follows: the files are
/// a caller's own, written by the container's program and by the commands a client runs
/// inside it, and they are RETAINED on the pod between those commands
/// ([`super::kubernetes_objects::PodObject::container_files`]) — so what one container
/// keeps is bounded here rather than by the session's own tree. A file past them is not
/// kept: the next command finds the container as these bounds left it.
pub const MAX_CONTAINER_FILES: usize = 64;
/// See [`MAX_CONTAINER_FILES`].
pub const MAX_CONTAINER_FILE_BYTES: usize = 64 * 1024;

/// The files `session` leaves in the container's OWN file system: what its program and the
/// commands a client runs in it wrote, within the bounds one container's file system is
/// kept to.
///
/// What the NODE put in the container is not its own and is not kept: the files of a volume
/// the pod mounts ([`volume_writes`] answers for those), the files the node materialised out
/// of the cluster's objects, the projected service account tokens its kubelet wrote and the
/// resolver configuration it wrote are all put in the container again every time a session
/// is built for it ([`container_session`]), from what the cluster holds NOW — so keeping a
/// copy would leave a stale one readable after the node stopped writing it, and would hold
/// a minted token in this service's state.
///
/// It is what makes a container's OWN storage outlive one command: the next session built
/// for the same container is seeded with it, so a file a client wrote inside the container
/// is there for the next command and for the program running there.
#[must_use]
fn container_file_system(
    session: &ShellSession,
    storage: ContainerStorage<'_>,
    aws: ContainerAwsDelivery<'_>,
) -> BTreeMap<String, String> {
    let seeded_by_the_node = |path: &str| -> bool {
        path == RESOLV_CONF_PATH
            || storage
                .mounts
                .iter()
                .any(|mount| path.starts_with(&format!("{}/", mount.mount_path)))
            || storage
                .materialized
                .iter()
                .any(|file| file.path == path)
            || aws.tokens.iter().any(|(written, _)| *written == path)
    };
    let mut kept = BTreeMap::new();
    let mut bytes = 0usize;
    for (path, contents) in session.tree_files() {
        if seeded_by_the_node(path) {
            continue;
        }
        if kept.len() >= MAX_CONTAINER_FILES {
            break;
        }
        let weighed = path.len().saturating_add(contents.len());
        if bytes.saturating_add(weighed) > MAX_CONTAINER_FILE_BYTES {
            continue;
        }
        bytes = bytes.saturating_add(weighed);
        kept.insert(path.to_string(), contents.to_string());
    }
    kept
}

/// The path inside the container at which the file `path` of a volume mounted at
/// `mount_path` is reached: the mount point and the file's own path under it.
#[must_use]
fn mounted_path(mount_path: &str, path: &str) -> String {
    format!("{mount_path}/{}", path.trim_start_matches('/'))
}

/// What the session's program left on each of the volumes `mounts`: the files under
/// each mount point, by their path under it.
///
/// A mount the container declared READ-ONLY answers nothing: the volume is not written
/// through such a mount, so what the program put under that path stays inside the
/// container.
#[must_use]
fn volume_writes(session: &ShellSession, mounts: &[ClaimMount]) -> Vec<WrittenVolume> {
    mounts
        .iter()
        .filter(|mount| !mount.read_only)
        .map(|mount| {
            let prefix = format!("{}/", mount.mount_path);
            WrittenVolume {
                volume_name: mount.volume_name.clone(),
                files: session
                    .tree_files()
                    .into_iter()
                    .filter_map(|(path, contents)| {
                        path.strip_prefix(&prefix)
                            .filter(|under| !under.is_empty())
                            .map(|under| (under.to_string(), contents.to_string()))
                    })
                    .collect(),
            }
        })
        .collect()
}

/// The leading lines of `lines` that fit in what is `left` of one pod's log budget,
/// taking what they weigh out of it ([`MAX_LOG_BYTES_PER_POD`]).
///
/// Once the budget is spent nothing more of that pod is kept: a manifest declaring many
/// containers therefore cannot multiply the per-container ceiling.
fn within_pod_log_budget(lines: Vec<String>, left: &mut usize) -> Vec<String> {
    let mut kept = Vec::new();
    for line in lines {
        if line.len() > *left {
            *left = 0;
            break;
        }
        *left -= line.len();
        kept.push(line);
    }
    kept
}

/// Run every container of `run`, in the pod's own order, and answer what each one did
/// beside the events the node's kubelet recorded, the lines each container wrote and what
/// each one LEFT on the volumes it mounted.
fn attempt(
    run: &DueRun,
) -> (
    PodRunRecord,
    Vec<EventObject>,
    Vec<ContainerOutput>,
    Vec<WrittenVolume>,
) {
    let mut record = PodRunRecord::default();
    let mut events = Vec::new();
    let mut written = Vec::new();
    let mut left: Vec<WrittenVolume> = Vec::new();
    // What the node's log file for each container of this pod holds, which is what a read
    // of the pod's log answers and what a delivery carries: as many bytes as one pod's
    // files hold together, and no more.
    let mut budget = MAX_LOG_BYTES_PER_POD;
    for container in &run.containers {
        // A container of an add-on's own workload is started by the node and keeps
        // running: there is no caller's vector to perform for it, so none is
        // performed and nothing of a run is claimed beyond the fact that it was
        // started ([`ContainerRun::Shipped`]).
        let (outcome, file) = if run.shipped_software {
            (ContainerRun::Shipped, ContainerLogFile::default())
        } else {
            let (outcome, file, wrote, commands, files) = run_declared_program(
                &container.program,
                &container.variables,
                PodEnvironment {
                    dns: &run.dns,
                    serving: &run.serving,
                    hostname: &run.hostname,
                    network: &run.network,
                },
                ContainerAwsDelivery {
                    tokens: &container.tokens,
                    cli: run.aws.as_ref(),
                },
                ContainerStorage {
                    mounts: &container.mounts,
                    materialized: &container.materialized,
                    // A container starts with a file system of its own holding nothing:
                    // what it holds is what this program and the commands a client runs
                    // inside it leave there.
                    held: &BTreeMap::new(),
                },
            );
            left.extend(wrote);
            if commands > 0 {
                record.commands.push((container.name.clone(), commands));
            }
            // Recorded for every container a program was performed for, EMPTY included: a
            // container whose file system holds nothing is a container whose files the
            // pod no longer keeps.
            record.files.push((container.name.clone(), files));
            (outcome, file)
        };
        match outcome {
            ContainerRun::Performed { .. }
            | ContainerRun::Shipped
            | ContainerRun::Serving { .. } => {
                // The two steps a kubelet records for a container whose image it has:
                // it creates the container and then starts it.
                for reason in [CONTAINER_REASON_CREATED, CONTAINER_REASON_STARTED] {
                    events.push(kubelet_event(
                        run,
                        &container.name,
                        reason,
                        format!("{reason} container {}", container.name),
                        EVENT_TYPE_NORMAL,
                    ));
                }
            }
            // The program the image holds is the one this container needed, and this
            // emulator starts no image: the container was never created, which is the
            // condition the kubelet records against it.
            ContainerRun::NotPerformed => events.push(kubelet_event(
                run,
                &container.name,
                PULL_REASON_FAILED,
                format!("Error: {POD_NO_CONTAINER_RUNTIME_MESSAGE}"),
                EVENT_TYPE_WARNING,
            )),
        }
        record.containers.push((container.name.clone(), outcome));
        // The environment this container was STARTED with, kept on the record: a command
        // run inside the container later is given exactly these variables, because a
        // container's environment is bound once ([`PodRunRecord::environments`]).
        record
            .environments
            .push((container.name.clone(), container.variables.clone()));
        let ContainerLogFile {
            lines,
            newline_terminated,
        } = file;
        let lines_held = lines.len();
        let held = within_pod_log_budget(lines, &mut budget);
        if !held.is_empty() {
            // The ONE recording of what this container wrote: the pod carries it, so a
            // read of its log answers it, and the delivery below carries the same lines.
            record.output.push((
                container.name.clone(),
                ContainerLogFile {
                    lines: held.clone(),
                    // A file cut short by the pod's budget ends at the end of a line.
                    newline_terminated: newline_terminated || held.len() < lines_held,
                },
            ));
            written.push(ContainerOutput {
                name: container.name.clone(),
                lines: held,
            });
        }
    }
    (record, events, written, left)
}

/// One event the node's kubelet recorded about a container of the pod `run` is for.
fn kubelet_event(
    run: &DueRun,
    container: &str,
    reason: &str,
    message: String,
    event_type: &str,
) -> EventObject {
    EventObject::of(RecordedEvent {
        involved_kind: INVOLVED_KIND_POD,
        involved_name: &run.pod_name,
        involved_uid: &run.pod_uid,
        // "If referring to a piece of an object instead of an entire object": the
        // container the step was for, in the form a kubelet names one.
        field_path: Some(format!("spec.containers{{{container}}}")),
        reason,
        message,
        event_type,
        component: EVENT_SOURCE_KUBELET,
        host: Some(run.node.clone()),
        at: run.at,
    })
}

