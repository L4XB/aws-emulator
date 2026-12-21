// SPDX-License-Identifier: CC0-1.0

//! The `exec` subresource of a pod: a command a client runs INSIDE one of a running
//! pod's containers, and what the client reads back on the connection the server
//! switched for it.
//!
//! # The rule this module implements
//!
//! A client reads and changes state that exists only inside a container by RUNNING a
//! command there: `POST /api/v1/namespaces/{namespace}/pods/{name}/exec` names the
//! command in its query (`command` once per word of the argument vector, `container`
//! for the container of a pod that declares several, and the descriptors the client
//! wants attached), and the API server answers it by SWITCHING the connection to a
//! remote-command protocol ([`super::kubernetes_remote_command`]) and carrying the
//! command's descriptors on it. A request made on a connection that stays HTTP is
//! refused rather than answered: there is nowhere for those descriptors to go, so the
//! upgrade is the answer this subresource has.
//!
//! What runs there is the container's OWN program catalog and the container's own
//! environment: the command is performed in the session that container's declared
//! program ran in ([`super::kubernetes_container_run::run_command`]), so a command that
//! fetches a cluster Service by its DNS name reaches the pods standing ready behind it
//! ([`super::kubernetes_container_http_client`]), one that reads the projected service
//! account token reads the token the node wrote into that container, and one that calls
//! AWS is signed as the credential the container's own variables resolve
//! ([`super::kubernetes_container_aws_cli`]). The command's exit status and the bytes it
//! wrote on each descriptor are that session's own; nothing is reported for a command
//! the container has no program for.
//!
//! A pod has to be RUNNING for a command to run in it — a pod whose containers have
//! terminated has nothing to run a command in, and neither has one no node has started
//! — and the container has to be one the pod declares. Each of those is refused with
//! the `Status` the API server refuses it with, before the connection is switched: a
//! client that asked for a container that is not there reads a refusal rather than an
//! upgrade that then carries nothing.

use ::std::collections::BTreeMap;
use ::std::time::{Duration, SystemTime};

use super::kubernetes_cluster_dns::PodDns;
use super::kubernetes_container_aws_cli::{
    self as container_aws_cli, ContainerAwsDelivery, PodContainerAwsCli, ProjectedIdentity,
    ProjectedTokenFile,
};
use super::kubernetes_container_http_client::PodNetwork;
use super::kubernetes_container_run::{self as container_run, PodEnvironment};
use super::kubernetes_container_sources::{ContainerSources, MountedFile};
use super::kubernetes_objects::{
    ApiRefusal, POD_PHASE_PENDING, POD_PHASE_RUNNING,
};
use super::kubernetes_persistent_volumes::{ClaimMount, WrittenVolume};
use super::kubernetes_pod_hostname::PodHostname;
use super::kubernetes_pod_servers::PodServing;
use super::kubernetes_remote_command::{
    AgreedUpgrade, CommandChannels, CommandOutcome, CommandStreams,
};
use super::pod_identity_plane::{AuthPlane, WebIdentityRedeemers};
use super::ComAmazonawsEksAwswesleyfrontendState as ServiceStore;

/// The subresource segment a command run inside a pod's container is addressed under.
pub const EXEC_SUBRESOURCE: &str = "exec";

/// The `Status` message a request to this subresource that asked for NO connection
/// upgrade is refused with: the command's descriptors have nowhere to go on a
/// connection that stays HTTP, which is what the API server states.
const UPGRADE_REQUIRED_MESSAGE: &str = "Upgrade request required";

/// How many bytes of STANDARD INPUT one command is handed.
///
/// EMULATOR ceiling, under the rule every bound of this service's data plane follows:
/// the bytes are a client's, so what one command can be handed is stated here, and a
/// client that sends more has the input it is given cut at this bound.
const MAX_INPUT_BYTES: usize = 64 * 1024;

/// How long the whole conversation of ONE command may take, from the switched
/// connection to the outcome the error channel reports.
///
/// The core's own HTTP request deadline, so a command run over this address is bounded
/// exactly as a request to it is: a client that asked for standard input and then sends
/// none cannot hold the connection past it, and neither can a command whose session
/// runs to its own bounds.
fn conversation_deadline() -> Duration {
    Duration::from_secs(::emulator_server::listener_caps::HTTP_REQUEST_DEADLINE_SECS)
}

/// What one request for a command inside a container asked for.
#[derive(Debug, Clone, Default)]
pub struct ExecAsked {
    /// `container`: the container of the pod to run the command in. `None` for a
    /// request that named none, which a pod declaring one container needs not.
    container: Option<String>,
    /// `command`: "the command to execute", one parameter per word of the argument
    /// vector — in the order the client sent them, which is the order the words are in.
    command: Vec<String>,
    /// `stdin`: whether the client attaches the command's standard input.
    stdin: bool,
    /// `stdout` and `stderr`: whether the client attaches each of the command's output
    /// descriptors. A descriptor the client did not attach is one nothing is written on.
    stdout: bool,
    stderr: bool,
    /// `tty`: whether the command runs with a TERMINAL attached, which is one stream
    /// for both of its output descriptors rather than two.
    tty: bool,
}

impl ExecAsked {
    /// The parameters `query` carries, or the `Status` the API server refuses a request
    /// that names no command at all with — a connection carrying the descriptors of a
    /// command that does not exist is not one this server switches.
    ///
    /// A parameter this server does not serve is ignored, as the API server ignores one
    /// it does not know. The words are held to the ceilings every argument vector this
    /// service performs is held to
    /// ([`super::kubernetes_container_run::within_program_ceilings`]), so a vector past
    /// them names no command.
    pub fn from_query(query: Option<&str>) -> Result<Self, ApiRefusal> {
        let mut asked = Self::default();
        for parameter in query.unwrap_or_default().split('&') {
            let Some((name, value)) = parameter.split_once('=') else {
                continue;
            };
            // A query parameter is written in the form encoding a client's own URL
            // encoder writes: a space travels as `+` there and a literal `+` as its
            // escape, so the one is read back as a space before the escapes are
            // decoded. It is what makes `sh -c "…"` — one word carrying blanks — the
            // one word the client sent.
            let decoded = ::smithy_server_runtime::percent_decode(&value.replace('+', " "));
            match name {
                // One parameter per word, so the words collect in the order they were
                // sent — including a word that is empty, which is an empty argument.
                "command" => asked.command.push(decoded),
                "container" if !decoded.is_empty() => asked.container = Some(decoded),
                "stdin" => asked.stdin = decoded == "true" || decoded == "1",
                "stdout" => asked.stdout = decoded == "true" || decoded == "1",
                "stderr" => asked.stderr = decoded == "true" || decoded == "1",
                "tty" => asked.tty = decoded == "true" || decoded == "1",
                _ => {}
            }
        }
        asked.command = container_run::within_program_ceilings(asked.command);
        if asked.command.is_empty() {
            return Err(ApiRefusal::bad_request(
                "a command must be specified to run in the container",
            ));
        }
        // A command with no descriptor attached at all is one whose output has nowhere
        // to go and whose input nothing writes, which is what the API server refuses.
        if !asked.stdin && !asked.stdout && !asked.stderr {
            return Err(ApiRefusal::bad_request(
                "you must specify at least 1 of stdin, stdout, stderr",
            ));
        }
        Ok(asked)
    }

    /// Whether the client runs the command with a TERMINAL attached.
    #[must_use]
    pub fn has_terminal(&self) -> bool {
        self.tty
    }
}

/// ONE command to run inside one container of a pod, read off the cluster while the
/// store was held: what to run, and everything the container it runs in HAS.
///
/// Carried as one value for the same reason a pod's own run is
/// ([`super::kubernetes_container_run`]): performing a caller's program takes no lock of
/// this service, so what the command reaches is a SNAPSHOT taken under the lock and then
/// handed to the thread that performs it.
pub struct PreparedExec {
    namespace: String,
    pod_name: String,
    /// The container the command runs in, which is the one the request named or — for a
    /// pod declaring exactly one — that container.
    container: String,
    command: Vec<String>,
    /// Whether the client attaches the command's standard input.
    stdin: bool,
    /// Whether the client attaches each of the command's output descriptors.
    stdout: bool,
    stderr: bool,
    /// Whether the command runs with a TERMINAL attached, which is one stream for both
    /// of its output descriptors rather than two.
    tty: bool,
    /// The environment variables that container runs with, which is the environment the
    /// command is given.
    variables: BTreeMap<String, String>,
    /// The persistent volumes that container mounts and what each one holds, so the
    /// command reads the files the container reads — and what it writes under a mount is
    /// kept on the volume ([`super::kubernetes_persistent_volumes`]).
    mounts: Vec<ClaimMount>,
    /// The files the node MATERIALISED into that container out of the pod's own
    /// declarations, so the command reads the ConfigMap value its mount makes readable
    /// exactly where the container's own program reads it
    /// ([`super::kubernetes_container_sources`]).
    materialized: Vec<MountedFile>,
    /// The projected service account tokens that container mounts, as the pod's spec
    /// asks for them: the node's kubelet projects one into the container, so a command
    /// reading that path reads a real token.
    projected: Vec<ProjectedTokenFile>,
    /// WHO those tokens are issued for, and `None` for a pod whose service account this
    /// cluster holds no object for.
    identity: Option<ProjectedIdentity>,
    /// The plane they are minted on and the registry a redeemer of one reads.
    auth: Option<AuthPlane>,
    /// See [`PreparedExec::auth`].
    redeemers: Option<WebIdentityRedeemers>,
    cluster_name: String,
    /// What the pod's own environment put in that container: its resolver, where a
    /// server its program started is reached, the name it reports as its own and what it
    /// reaches inside the cluster.
    dns: PodDns,
    serving: PodServing,
    hostname: PodHostname,
    network: PodNetwork,
    /// The AWS CLI the command runs, whose calls are signed as the credential the
    /// container's own variables resolve. `None` on a thread with no async runtime to
    /// drive such a call on, whose containers then get no such program at all.
    aws: Option<PodContainerAwsCli>,
    /// The FILES that container's own file system holds, so a command reads what the
    /// container's program and the commands before it left there
    /// ([`super::kubernetes_objects::PodObject::container_files`]).
    held: BTreeMap<String, String>,
    /// The container's OWN declared program, and whether it has NO END OF ITS OWN
    /// ([`container_run::ContainerRun::is_unending`]).
    ///
    /// Such a program is still running in the container, so what a command a client runs
    /// there LEAVES can change what it does — a file it watches for. The program is
    /// therefore performed again from the container as that command left it, and the work
    /// the cluster observes it doing is what that performance came to
    /// ([`super::kubernetes_container_usage`]): which is how a client drives load into a
    /// workload and how it stops it again.
    standing_program: Vec<String>,
}

/// Written by hand rather than derived, for the reason the pod's own run is
/// ([`super::kubernetes_container_run`]): this value carries the EKS Auth plane and the
/// in-process seam a call from inside the container travels over, neither of which
/// renders — and the seam holds the emulator's own credentials, which go into no log.
/// What is diagnosable is which container the command is for.
impl ::std::fmt::Debug for PreparedExec {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("PreparedExec")
            .field("namespace", &self.namespace)
            .field("pod_name", &self.pod_name)
            .field("container", &self.container)
            .field("words", &self.command.len())
            .finish_non_exhaustive()
    }
}

/// Route one request to a pod's `exec` subresource: the command to run inside the
/// container, or the `Status` the API server refuses the request with.
///
/// The answer of a request this server will serve is the `101` the connection is
/// switched with, which the caller writes once this command has been prepared
/// ([`super::kubernetes_api`]) — so the prepared command is answered through `prepared`
/// rather than as a document, because there is no document: what the client reads is the
/// command's own descriptors on the switched connection.
///
/// `request` carries what deciding it needs, the remote-command protocol the client and
/// this server agreed on included — a request that asked for no upgrade at all names
/// none, and is refused.
pub fn routed(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    request: &super::kubernetes_api::ApiRequest<'_>,
    namespace: &str,
    pod_name: &str,
    prepared: &mut Option<PreparedExec>,
) -> Result<(u16, ::serde_json::Value), ApiRefusal> {
    let (method, path) = (request.method, request.path);
    // A client ASKS for the connection either way round — the command is named in the
    // query, so the request carries no body — and the API server serves both.
    if method != ::http::Method::POST.as_str() && method != ::http::Method::GET.as_str() {
        return Err(ApiRefusal::method_not_allowed(method, path));
    }
    let asked = ExecAsked::from_query(request.query)?;
    if request.agreed_upgrade.is_none() {
        return Err(ApiRefusal::bad_request(UPGRADE_REQUIRED_MESSAGE));
    }
    let plan = plan(state, key, namespace, pod_name, &asked)?;
    *prepared = Some(plan);
    Ok((
        ::http::StatusCode::SWITCHING_PROTOCOLS.as_u16(),
        ::serde_json::Value::Null,
    ))
}

/// The command to run, read off the cluster the request addressed.
///
/// Refused where the pod cannot run a command: one this cluster does not hold, one no
/// node has started, one whose containers have terminated, and a container the pod
/// declares none of — each in the sentence the API server refuses it with.
fn plan(
    state: &::engine::ServiceState<ServiceStore>,
    key: &(String, String),
    namespace: &str,
    pod_name: &str,
    asked: &ExecAsked,
) -> Result<PreparedExec, ApiRefusal> {
    let store = state.lock();
    let plane = store
        .kubernetes_api
        .get(key)
        .ok_or_else(|| ApiRefusal::not_found("clusters", &key.1))?;
    // The namespace the pod is addressed in, and the pod itself: a namespace this cluster
    // does not hold holds no pod of that name either, so both are refused as the pod the
    // request named not being there.
    let held = plane.objects.namespaces.get(namespace);
    let pod = held
        .and_then(|held| held.pods.get(pod_name))
        .ok_or_else(|| ApiRefusal::not_found("pods", pod_name))?;
    // The container the command runs in, chosen the way every other request that
    // addresses one container of a pod chooses it
    // ([`super::kubernetes_pod_logs::chosen_container`]) — so a container the pod
    // declares none of is refused in one wording, whichever subresource addressed it.
    let container = super::kubernetes_pod_logs::chosen_container(
        pod,
        pod_name,
        asked.container.as_deref(),
    )?;
    if pod.node_name.is_none() {
        return Err(ApiRefusal::bad_request(format!(
            "pod {pod_name} does not have a host assigned"
        )));
    }
    // Only a RUNNING pod has a container to run a command in: one whose containers
    // have not been started yet has nothing running, and one whose containers have
    // terminated has nothing left.
    if pod.phase != POD_PHASE_RUNNING {
        let waiting = pod.phase == POD_PHASE_PENDING;
        let state = if waiting { "pending" } else { "completed" };
        return Err(ApiRefusal::bad_request(format!(
            "cannot exec into a container in a {state} pod; current phase is {}",
            pod.phase
        )));
    }
    // The container the choice above resolved, as the pod's spec declares it: it is one
    // of the declared containers, because that is what the choice resolved against.
    let declared = declared_container(&pod.spec, &container)
        .ok_or_else(|| ApiRefusal::internal("the addressed container could not be read"))?;
    // The volumes the pod mounts, and what each of them holds: a pod whose claims this
    // cluster has not bound has no storage to mount, which is a pod whose containers
    // were never created.
    let mounts = plane
        .objects
        .pod_claim_mounts(namespace, &pod.spec)
        .unwrap_or_default();
    // What the node MATERIALISED into that container out of the pod's own declarations:
    // the environment every entry it sourced from elsewhere holds and the files the
    // volumes of the cluster's own objects are readable as
    // ([`super::kubernetes_container_sources`]) — read here, so a command runs with
    // exactly what the container's own program ran with.
    let sources = held
        .map(|held| ContainerSources::of(held, namespace, pod_name, pod))
        .unwrap_or_default();
    Ok(PreparedExec {
        namespace: namespace.to_string(),
        pod_name: pod_name.to_string(),
        command: asked.command.clone(),
        stdin: asked.stdin,
        stdout: asked.stdout,
        stderr: asked.stderr,
        tty: asked.tty,
        // A container's environment is bound ONCE, when the node created the container,
        // so a command is given the variables that container was STARTED with — a later
        // change to an object one of them was sourced from does not reach a container that
        // is already running ([`container_run::PodRunRecord::environments`]). The
        // declarations are resolved afresh only for a container no run was recorded for,
        // which is a container no command runs in anyway.
        variables: pod
            .run
            .as_ref()
            .and_then(|run| run.environment_of(&container))
            .cloned()
            .unwrap_or_else(|| sources.variables(&declared)),
        // The files the node materialises into the container are the volume's, which the
        // node keeps up to date: a projected volume of an object "will be updated" when
        // that object changes, so a command reads the value the object holds NOW.
        materialized: sources.mounted_files(&pod.spec, &declared),
        mounts: mounts
            .into_iter()
            .filter(|mount| mount.container == container)
            .collect(),
        projected: container_aws_cli::projected_token_files(
            &pod.spec,
            &declared,
            Duration::from_secs(super::kubernetes_pod_identity::PROJECTED_TOKEN_SECONDS),
        ),
        identity: held
            .and_then(|held| held.service_accounts.get(&pod.service_account_name))
            .map(|account| ProjectedIdentity {
                namespace: namespace.to_string(),
                service_account: pod.service_account_name.clone(),
                service_account_uid: account.uid.clone(),
                pod_name: pod_name.to_string(),
                pod_uid: pod.uid.clone(),
            }),
        auth: plane.auth.clone(),
        redeemers: plane.web_identity.clone(),
        cluster_name: key.1.clone(),
        dns: PodDns::of(&plane.objects, namespace, &pod.spec),
        serving: PodServing::new(pod.address.as_ref().map(|held| held.address.clone())),
        hostname: PodHostname::of(namespace, pod_name, &pod.spec),
        network: PodNetwork::of(
            &plane.objects,
            PodDns::of(&plane.objects, namespace, &pod.spec),
            plane.serving.clone(),
        ),
        aws: PodContainerAwsCli::new(plane.callback.clone(), &key.0, &key.1, pod_name),
        held: pod
            .container_files
            .get(&container)
            .cloned()
            .unwrap_or_default(),
        // The container's own program, for a container that is still performing one with no
        // end of its own: a container whose program ENDED, one running software this
        // emulator ships and one running a server is performing nothing a command of this
        // client could change.
        standing_program: pod
            .run
            .as_ref()
            .and_then(|run| run.of(&container))
            .filter(|held| {
                matches!(held, container_run::ContainerRun::Performed { .. })
                    && held.is_unending()
            })
            .map(|_| container_run::declared_program(&declared))
            .unwrap_or_default(),
        container,
    })
}

/// The container `name` of the pod's spec, as the manifest declares it — and `None` for
/// a name the spec declares no container of.
#[must_use]
fn declared_container(spec: &::serde_json::Value, name: &str) -> Option<::serde_json::Value> {
    ["containers", "initContainers"]
        .into_iter()
        .filter_map(|member| spec.get(member))
        .filter_map(::serde_json::Value::as_array)
        .flatten()
        .find(|container| {
            container.get("name").and_then(::serde_json::Value::as_str) == Some(name)
        })
        .cloned()
}

/// Carry ONE command's conversation on the connection the server switched: read the
/// standard input the client attached, run the command inside the container, write what
/// it wrote on each descriptor and report the outcome.
///
/// Called on a task of its own, after the `101` has been written — which is what hands
/// back the connection this runs on. The WHOLE conversation is bounded by
/// [`conversation_deadline`], so a client that holds the switched connection open
/// without ever ending its input cannot hold a task of this process past it. Running
/// the command is synchronous, CPU-BOUND work, so it is performed OFF the runtime's
/// workers ([`::tokio::task::spawn_blocking`]), exactly as a pod's own containers are:
/// the credential exchange a command makes blocks that thread, and no store of this
/// service is held across any of it.
pub async fn served(
    state: ::engine::ServiceState<ServiceStore>,
    key: (String, String),
    prepared: PreparedExec,
    agreed: AgreedUpgrade,
    terminal: bool,
    upgraded: ::hyper::upgrade::OnUpgrade,
) {
    let carried = carried(state, key, prepared, agreed, terminal, upgraded);
    if ::tokio::time::timeout(conversation_deadline(), carried)
        .await
        .is_err()
    {
        ::tracing::debug!(
            "a command run inside a pod's container did not conclude within the server's \
             deadline"
        );
    }
}

/// The conversation itself; see [`served`], which bounds it.
async fn carried(
    state: ::engine::ServiceState<ServiceStore>,
    key: (String, String),
    prepared: PreparedExec,
    agreed: AgreedUpgrade,
    terminal: bool,
    upgraded: ::hyper::upgrade::OnUpgrade,
) {
    let Ok(connection) = upgraded.await else {
        // The connection was never handed back: the client went away between the `101`
        // and the switch, so there is nothing to carry a command on and nothing ran.
        return;
    };
    let deadline = ::tokio::time::Instant::now() + conversation_deadline();
    let mut channels =
        CommandChannels::over(::hyper_util::rt::TokioIo::new(connection), agreed).await;
    // The command's standard input, for a client that attached it: what it had sent by
    // the time it stated that it will write no more is the whole of the input.
    let input = if prepared.stdin {
        Some(channels.standard_input(MAX_INPUT_BYTES, deadline).await)
    } else {
        None
    };
    let performed_in = (
        prepared.namespace.clone(),
        prepared.pod_name.clone(),
        prepared.container.clone(),
    );
    let performed =
        ::tokio::task::spawn_blocking(move || prepared.performed(input, SystemTime::now())).await;
    // A fault of this process rather than of the request: the command could not be
    // performed at all, so nothing of an outcome is claimed for it.
    let Ok((streams, left, commands, container_state)) = performed else {
        return;
    };
    // What the command LEFT on the volumes the container mounts, stored on those
    // volumes: the files are the volume's own, so the next reader of the same claim
    // reads them ([`super::kubernetes_persistent_volumes`]).
    //
    // Beside it, the WORK the command did INSIDE the container, recorded on the pod: a
    // client drives load into a workload by running commands in its containers, and what
    // the cluster measures of a container is the work it observed it do
    // ([`super::kubernetes_container_usage`]).
    //
    // And the container ITSELF as the command left it: the files it now holds, and what
    // its own standing program came to when it was performed again over them — a program
    // with no end of its own is still running there, so a file this command wrote is what
    // it reads next, which is how a client starts and stops the work a workload does.
    let PerformedInContainer { files, standing } = container_state;
    {
        let (namespace, pod_name, container) = performed_in;
        let at = SystemTime::now();
        let mut store = state.lock();
        if let Some(plane) = store.kubernetes_api.get_mut(&key) {
            plane.objects.store_volume_writes(left);
            if let Some(pod) = plane
                .objects
                .namespaces
                .get_mut(&namespace)
                .and_then(|held| held.pods.get_mut(&pod_name))
            {
                pod.work
                    .performed_commands(&container, at, commands);
                // The container's own file system as this command left it, in both
                // directions: a command that removed the last file of it leaves the pod
                // keeping none.
                match files.is_empty() {
                    true => {
                        pod.container_files.remove(&container);
                    }
                    false => {
                        pod.container_files.insert(container.clone(), files);
                    }
                }
                if let Some(standing) = standing {
                    pod.work.performed_work(
                        &container,
                        at,
                        standing.over,
                        standing.unending,
                        standing.commands,
                    );
                }
            }
        }
    }
    channels.finished(&streams, terminal).await;
}

/// The container as one command a client ran inside it LEFT it.
#[derive(Debug, Default)]
struct PerformedInContainer {
    /// The files the container's own file system now holds
    /// ([`super::kubernetes_objects::PodObject::container_files`]).
    files: BTreeMap<String, String>,
    /// What the container's own standing program came to when it was performed again over
    /// them, and `None` for a container performing no such program.
    standing: Option<StandingRun>,
}

/// What one performance of a container's own standing program came to: the span it ran
/// over, whether it has an end of its own, and the work it did
/// ([`super::kubernetes_container_usage::PodWork::performed_work`]).
#[derive(Debug)]
struct StandingRun {
    over: Duration,
    unending: bool,
    commands: usize,
}

impl PreparedExec {
    /// Whether this command runs with a TERMINAL attached: both of its output
    /// descriptors reach the same terminal, so what it writes on either travels on one
    /// channel ([`CommandChannels::finished`]).
    #[must_use]
    pub fn has_terminal(&self) -> bool {
        self.tty
    }

    /// Run the command and answer what the client reads back, beside what it left on
    /// the volumes the container mounts and the container as it left it.
    ///
    /// Performed on a BLOCKING thread with no store of this service held: minting the
    /// projected tokens the container mounts takes the EKS Auth plane's lock and the
    /// command's own calls block this thread, exactly as a pod's container start does.
    #[must_use]
    fn performed(
        self,
        input: Option<String>,
        now: SystemTime,
    ) -> (
        CommandStreams,
        Vec<WrittenVolume>,
        usize,
        PerformedInContainer,
    ) {
        // The projected service account tokens the node's kubelet wrote into this
        // container, issued for the identity the pod runs as — the same minting the
        // container's own start performs, so a command reads the token its program
        // reads.
        let tokens = match (&self.identity, self.projected.is_empty()) {
            (Some(identity), false) => container_aws_cli::minted_projected_tokens(
                self.auth.as_ref(),
                &self.cluster_name,
                self.redeemers.as_ref(),
                identity,
                &self.projected,
                now,
            ),
            _ => Vec::new(),
        };
        let (command, mut left, files) = container_run::run_command(
            &self.command,
            &self.variables,
            PodEnvironment {
                dns: &self.dns,
                serving: &self.serving,
                hostname: &self.hostname,
                network: &self.network,
            },
            ContainerAwsDelivery {
                tokens: &tokens,
                cli: self.aws.as_ref(),
            },
            container_run::ContainerStorage {
                mounts: &self.mounts,
                materialized: &self.materialized,
                held: &self.held,
            },
            input,
        );
        // The container's OWN program, performed again from the container as this command
        // left it: it has no end of its own, so it is still running there and what this
        // command wrote inside the container — the file such a program watches for — is
        // what it reads next. A container performing no such program is left exactly as it
        // was.
        let (standing, files) = match self.standing_program.is_empty() {
            true => (None, files),
            false => {
                let (run, _log, wrote, commands, files) = container_run::run_declared_program(
                    &self.standing_program,
                    &self.variables,
                    PodEnvironment {
                        dns: &self.dns,
                        serving: &self.serving,
                        hostname: &self.hostname,
                        network: &self.network,
                    },
                    ContainerAwsDelivery {
                        tokens: &tokens,
                        cli: self.aws.as_ref(),
                    },
                    container_run::ContainerStorage {
                        mounts: &self.mounts,
                        materialized: &self.materialized,
                        held: &files,
                    },
                );
                left.extend(wrote);
                (Some((run, commands)), files)
            }
        };
        let outcome = match command.status {
            Some(status) => CommandOutcome::Exited(status),
            // The container has no program of that name, so nothing was started: the
            // runtime's own account of a command it could not start is what the client
            // reads, and no exit status is claimed for it.
            None => CommandOutcome::NotStarted(not_started_message(&self.command)),
        };
        // A descriptor the client did not ATTACH is one nothing is written on: a client
        // that asked for standard output alone reads what the command wrote there and
        // nothing else. With a terminal attached both descriptors reach that terminal,
        // which is the one stream the output channel carries.
        let standard_output = if self.stdout {
            command.standard_output
        } else {
            Vec::new()
        };
        let attached_error = if self.tty { self.stdout } else { self.stderr };
        let standard_error = if attached_error {
            command.standard_error
        } else {
            Vec::new()
        };
        (
            CommandStreams {
                standard_output,
                standard_error,
                outcome,
            },
            left,
            // The work this command did inside the container, which the caller records on
            // the pod ([`super::kubernetes_container_usage`]).
            command.performed_commands,
            // The container as this command left it: the files it holds, and the standing
            // run of its own program performed again over them.
            PerformedInContainer {
                files,
                standing: standing.map(|(run, commands)| StandingRun {
                    over: run.ran_for(),
                    unending: run.is_unending(),
                    commands,
                }),
            },
        )
    }
}

/// The runtime's own account of a command it could not START: the program named is not
/// one the container has, so the exec failed before anything ran.
#[must_use]
fn not_started_message(command: &[String]) -> String {
    let program = command.first().map(String::as_str).unwrap_or_default();
    format!(
        "exec: \"{program}\": executable file not found in $PATH: unable to start container \
         process"
    )
}
