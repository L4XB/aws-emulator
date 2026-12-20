// SPDX-License-Identifier: CC0-1.0

//! The AgentCore RUNTIME plane's view of an agent runtime: which runtime and which
//! endpoint a data-plane call addresses, and the sessions running in one.
//!
//! An agent runtime, and every endpoint on it, is created through the CONTROL plane
//! (`CreateAgentRuntime`, `CreateAgentRuntimeEndpoint`) — a different service — so this
//! plane creates neither and resolves what a request names against the component that
//! OWNS it, exactly as the browser plane resolves a browser ([`super::browser`]). A
//! request is addressed to an ENDPOINT of a runtime: the `qualifier` names it and a
//! request that names none addresses the endpoint the service manages
//! ([`DEFAULT_RUNTIME_QUALIFIER`]), so "the runtime does not exist" and "that alias does
//! not exist on it" are the same answer to the caller — which is why the sentence below
//! names both the qualifier and the agent.
//!
//! The SESSIONS running in a runtime are this plane's own: a session is established by an
//! invocation of the runtime and stopped by `StopRuntimeSession`, so the records live in
//! this service's store ([`RuntimeSessionRecord`]) and every read of one goes through the
//! lookups here.

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::{MAX_COMMAND_FILES, MAX_COMMAND_FILE_BYTES, MAX_COMMAND_TREE_BYTES};
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control_plane;

use super::ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState;

/// The endpoint alias a runtime call addresses when it names no `qualifier`: "If you don't
/// provide a value, the DEFAULT alias is used" (source: `smithy_query(query="operation",
/// operation="StopRuntimeSession")`, member `qualifier`) — which is the endpoint the
/// control plane establishes with every runtime, under the same name.
pub const DEFAULT_RUNTIME_QUALIFIER: &str = control_plane::state::DEFAULT_RUNTIME_ENDPOINT;

/// The `resource_type` field of `AgentRuntimeArn`,
/// `arn:aws:bedrock-agentcore:<region>:<account>:runtime/<agentRuntimeId>`, which is what
/// a data-plane request carries as its `agentRuntimeArn` label.
const RUNTIME_ARN_RESOURCE: &str = "runtime";

/// The most runtime sessions this emulator retains, over every runtime: the least recently
/// written record gives way once the store passes it.
///
/// An EMULATOR ceiling, not an AWS quota: a caller names the `runtimeSessionId` every
/// invocation inserts under, so without a bound a caller looping on invocations would grow
/// this process's memory without end.
pub const MAX_RUNTIME_SESSIONS: usize = 1_000;

/// How AWS words a runtime call that resolved no endpoint to address: neither the alias the
/// request asked for nor the agent it asked for it on could be resolved, so the sentence
/// names both — the qualifier the request carried (or the default alias it fell back to)
/// and the agent ARN it addressed.
///
/// One sentence for every operation of the runtime plane, so two of them cannot word the
/// same condition differently; which modelled error carries it is each operation's own
/// choice, because each names its own error variants.
pub fn runtime_endpoint_not_found(qualifier: &str, agent_runtime_arn: &str) -> String {
    format!(
        "No endpoint or agent found with qualifier '{qualifier}' for agent \
         '{agent_runtime_arn}'"
    )
}

/// How AWS words a call addressed to a runtime session that is not running: the SESSION the
/// request named, and nothing else of the request.
///
/// A session exists only because an invocation of the runtime established it and a stop ends
/// it, so an id no invocation ever used and an id whose session was already stopped address
/// the same thing — nothing that is running — and AWS folds both into the one sentence:
/// fixed text around the session id the request carried. The agent the session ran in is not
/// named: the caller addressed a session, and it is the session that is not there.
pub fn runtime_session_not_found(runtime_session_id: &str) -> String {
    format!("Session {runtime_session_id} not found or has been terminated")
}

/// How AWS words an invocation whose agent answered with a failure of its OWN: the status
/// the agent's response carried, and where to read what it wrote.
///
/// Fixed text around the one variable part, which is the agent's own status code — not the
/// invocation's, and not the identifier the request named.
#[must_use]
pub fn runtime_answered_error(status: u16) -> String {
    format!(
        "Received error ({status}) from runtime. Please check your CloudWatch logs for more \
         information."
    )
}

/// The refusal an invocation earns for the answer its agent gave, and `None` for an answer
/// the invocation reports as its own.
///
/// An agent serves an invocation over HTTP, so the status it answers with is its verdict on
/// that invocation: a 2xx is an answer the caller is handed (with the agent's own status on
/// the response, which `statusCode` is bound to), and anything else is the agent reporting
/// that it could not serve the call — which the caller is told as the modelled
/// `RuntimeClientError` rather than being handed as the invocation's own answer.
#[must_use]
pub fn runtime_answer_refusal(status: u16) -> Option<String> {
    (!(200..300).contains(&status)).then(|| runtime_answered_error(status))
}

/// How AWS refuses a runtime call whose `agentRuntimeArn` label is not an ARN and whose
/// request names no account for the agent id it carries instead.
///
/// The label takes either the runtime's ARN or its `agentRuntimeId`; an id names no account
/// of its own, so the `accountId` query is what says whose runtime it is, and a request that
/// states neither addresses nothing. Fixed text: it names no value the request carried.
pub const AGENT_ID_WITHOUT_ACCOUNT: &str =
    "accountID is required when agentRuntimeArn is provided as agentId instead of \
     agentRuntimeArn";

/// The refusal a runtime call earns for the value its `agentRuntimeArn` label carries, and
/// `None` for a value that addresses a runtime.
///
/// `InvokeAgentRuntime$agentRuntimeArn` targets a plain `String` with no `@pattern` (source:
/// smithy_query query="operation" operation="InvokeAgentRuntime"), so the request boundary
/// applies no form to it and the form is this plane's to read: a well-formed ARN addresses
/// the runtime it names, and any other value is the `agentRuntimeId` alone, which addresses
/// one only together with the `accountId` the request states ([`AGENT_ID_WITHOUT_ACCOUNT`]).
/// RECORDED: a label that is no ARN, with no `accountId` beside it, is refused
/// `ValidationException` while a well-formed ARN naming no runtime is the
/// `ResourceNotFoundException` [`runtime_endpoint_not_found`] words.
#[must_use]
pub fn agent_runtime_target_refusal(
    agent_runtime_arn: &str,
    account_id: Option<&str>,
) -> Option<&'static str> {
    if ::service_common::arn::parse(agent_runtime_arn).is_some() {
        return None;
    }
    account_id
        .filter(|account| !account.is_empty())
        .is_none()
        .then_some(AGENT_ID_WITHOUT_ACCOUNT)
}

/// The sentence a call is refused with when the component that owns agent runtimes cannot
/// be reached, which is this emulator's fault and not the request's.
pub const RUNTIME_STORE_UNAVAILABLE: &str =
    "the shared engine does not carry the AgentCore control plane's state";

/// Why a call addressed to an agent runtime endpoint cannot be served, with the sentence it
/// is refused with. Which modelled error carries the sentence is the operation's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeEndpointUnavailable {
    /// Neither the agent nor the alias the request named resolved: the modelled
    /// `ResourceNotFoundException`, worded by [`runtime_endpoint_not_found`].
    NotFound(String),
    /// The component that owns agent runtimes could not be reached: a modelled
    /// `InternalServerException`.
    StoreUnavailable(String),
}

/// The endpoint of an agent runtime a data-plane call addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRuntimeEndpoint {
    /// The `agentRuntimeId` the request's ARN named.
    pub agent_runtime_id: String,
    /// The endpoint the call is addressed to: the `qualifier` it named, else
    /// [`DEFAULT_RUNTIME_QUALIFIER`].
    pub endpoint_name: String,
}

/// Resolve the agent runtime endpoint a data-plane call addresses, read off the component
/// that OWNS agent runtimes.
///
/// `Ok` only for an endpoint that exists on a runtime this account still holds, or for the
/// default alias of the AgentCore Runtime environment the service manages for a HARNESS
/// (the runtime a harness invocation runs its session in): an ARN naming no runtime of this
/// account, a runtime whose deletion the clock has already carried out, and a qualifier
/// naming no endpoint on it are all the one answer [`runtime_endpoint_not_found`] words —
/// AWS tells a caller neither which of the two was missing nor whether the agent belongs to
/// somebody else.
///
/// Reading the owner's store materialises the runtime removals the clock has already made
/// due (`expire_deleted_agent_runtimes`), which were owed at this instant whether or not
/// anybody called; nothing else about the owner's state is changed, so a REPORTING
/// operation of this plane may resolve through this too.
pub fn resolve_runtime_endpoint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    agent_runtime_arn: &str,
    qualifier: Option<&str>,
    now: SystemTime,
) -> Result<ResolvedRuntimeEndpoint, RuntimeEndpointUnavailable> {
    let endpoint_name = qualifier
        .filter(|named| !named.is_empty())
        .unwrap_or(DEFAULT_RUNTIME_QUALIFIER)
        .to_string();
    let missing = || {
        RuntimeEndpointUnavailable::NotFound(runtime_endpoint_not_found(
            &endpoint_name,
            agent_runtime_arn,
        ))
    };
    // The `agentRuntimeArn` label addresses one runtime: an ARN names it by its resource
    // field, and any other value is the `agentRuntimeId` itself — which addresses a runtime
    // of the account the request's own `accountId` names, checked by the caller before this
    // ([`agent_runtime_target_refusal`]).
    let addressed_by_arn = ::service_common::arn::parse(agent_runtime_arn).is_some();
    let agent_runtime_id = if addressed_by_arn {
        let Some(id) =
            ::service_common::arn::resource_id_of_type(agent_runtime_arn, RUNTIME_ARN_RESOURCE)
                .filter(|id| !id.is_empty())
        else {
            return Err(missing());
        };
        id
    } else {
        agent_runtime_arn
    };
    let Some(control) = control_plane::state::service_state(engine) else {
        return Err(RuntimeEndpointUnavailable::StoreUnavailable(
            RUNTIME_STORE_UNAVAILABLE.to_string(),
        ));
    };
    let mut store = control.lock();
    store.expire_deleted_agent_runtimes(now);
    let Some(runtime) = store.agent_runtimes.get(agent_runtime_id) else {
        // A harness runs on an AgentCore Runtime environment the SERVICE manages for it
        // (`harness_runtime_environment`), which is a runtime nothing created with
        // `CreateAgentRuntime` and which therefore holds no endpoint record: it is
        // addressed under the default alias alone, and the harness that owns it is what
        // makes it exist.
        let managed = store
            .harnesses
            .values()
            .any(|harness| harness.environment.agent_runtime_arn == agent_runtime_arn);
        if managed && endpoint_name == DEFAULT_RUNTIME_QUALIFIER {
            return Ok(ResolvedRuntimeEndpoint {
                agent_runtime_id: agent_runtime_id.to_string(),
                endpoint_name,
            });
        }
        return Err(missing());
    };
    // A runtime whose ARN names another account's runtime is not this account's, however
    // well-formed the value is: the stored runtime's own ARN is the one that addresses it. A
    // request that named the runtime by ID addressed it by that id alone, so there is no
    // second spelling to agree with.
    if addressed_by_arn && runtime.agent_runtime_arn != agent_runtime_arn {
        return Err(missing());
    }
    if !runtime.endpoints.contains_key(&endpoint_name) {
        return Err(missing());
    }
    Ok(ResolvedRuntimeEndpoint {
        agent_runtime_id: agent_runtime_id.to_string(),
        endpoint_name,
    })
}

/// One session running in an agent runtime, as an invocation of that runtime established
/// it and `StopRuntimeSession` stops it.
///
/// The session is keyed by the runtime it runs in and the `runtimeSessionId` the caller
/// invoked under, which is how every call that addresses one names it.
#[derive(Debug, Clone)]
pub struct RuntimeSessionRecord {
    /// The `agentRuntimeId` of the runtime this session runs in.
    pub agent_runtime_id: String,
    /// The endpoint alias the invocation that established the session addressed.
    pub endpoint_name: String,
    /// The `runtimeSessionId` the session is addressed by.
    pub runtime_session_id: String,
    /// When the invocation that established the session arrived.
    pub started_at: SystemTime,
    /// When the session was last written, which is what the eviction order is taken from.
    pub written_at: SystemTime,
    /// Set by the stop that ended the session: a stopped session runs nothing more, and a
    /// second stop of it has nothing left to stop.
    pub stopped_at: Option<SystemTime>,
    /// The FILESYSTEM of this session, keyed by the path each file is held at.
    ///
    /// One session has ONE filesystem, and every call of that session works over it: the
    /// commands sent to it ([`super::run_runtime_command`]) and the invocations delivered to
    /// the agent running in it ([`super::run_agent`]) alike — so a file a command wrote is a
    /// file the next command of that session reads AND a file the agent reads when it is next
    /// invoked there, and a file the agent wrote is one a later command finds. No call of
    /// another session can see any of it. Empty for a session nothing has written in.
    pub session_files: BTreeMap<String, String>,
}

impl RuntimeSessionRecord {
    /// A session established at `now` by an invocation of `endpoint_name` on
    /// `agent_runtime_id`.
    pub fn started(
        agent_runtime_id: &str,
        endpoint_name: &str,
        runtime_session_id: &str,
        now: SystemTime,
    ) -> Self {
        Self {
            agent_runtime_id: agent_runtime_id.to_string(),
            endpoint_name: endpoint_name.to_string(),
            runtime_session_id: runtime_session_id.to_string(),
            started_at: now,
            written_at: now,
            stopped_at: None,
            session_files: BTreeMap::new(),
        }
    }

    /// Whether this session is still running, so there is something for a stop to stop.
    pub fn is_running(&self) -> bool {
        self.stopped_at.is_none()
    }
}

/// The session's filesystem after a call that worked over the part of it rooted at `root`:
/// what that call LEFT there, beside the entries outside it, which the call neither saw nor
/// could write.
///
/// A command of a session works over the whole filesystem, while an invocation delivered to
/// the agent sees the one writable directory the runtime gives the deployed code
/// ([`super::run_agent`]), so what a call wrote is authoritative for the paths it could reach
/// and for no others — which is what keeps a file written under another path from being
/// dropped by the next invocation.
///
/// The result is held to what one session's filesystem may hold
/// ([`MAX_COMMAND_FILES`], [`MAX_COMMAND_FILE_BYTES`], [`MAX_COMMAND_TREE_BYTES`]), because
/// what a run leaves behind is caller-written: a file past the per-file ceiling is not kept,
/// and the entries are taken in path order until the count or the total is reached.
pub(crate) fn session_files_after(
    held: &BTreeMap<String, String>,
    root: &str,
    left: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let under_root = |path: &str| path == root || path.starts_with(&format!("{root}/"));
    let kept = held
        .iter()
        .filter(|(path, _)| !under_root(path))
        .map(|(path, contents)| (path.clone(), contents.clone()));
    let written = left.into_iter().filter(|(path, _)| under_root(path));
    let mut files: BTreeMap<String, String> = BTreeMap::new();
    let mut bytes = 0usize;
    for (path, contents) in kept.chain(written) {
        // The count and the total are ceilings on the WHOLE set, so reaching either ends the
        // walk; the per-file ceiling is a property of one entry, so a file past it is left out
        // and the rest are still taken.
        if files.len() >= MAX_COMMAND_FILES {
            break;
        }
        if contents.len() > MAX_COMMAND_FILE_BYTES {
            continue;
        }
        let grown = bytes
            .saturating_add(path.len())
            .saturating_add(contents.len());
        if grown > MAX_COMMAND_TREE_BYTES {
            break;
        }
        bytes = grown;
        files.insert(path, contents);
    }
    files
}

/// The key one runtime session is held under: the runtime it runs in and the id it was
/// invoked with, so two runtimes' sessions cannot collide on one id.
fn session_key(agent_runtime_id: &str, runtime_session_id: &str) -> String {
    format!("{agent_runtime_id}/{runtime_session_id}")
}

/// Mint the `runtimeSessionId` an invocation that named none runs under.
///
/// The id has to satisfy BOTH shapes it travels in: the one the answer reports it as
/// (`SessionId`, pattern `^[a-zA-Z0-9][a-zA-Z0-9-_]*$`, length 1..100) and the one a later
/// call addresses the same session by (`SessionType`, length 33..256), so it is exactly 33
/// characters — the instant the session was established in epoch milliseconds and the
/// engine-wide sequence, sixteen lowercase hex digits each, which keeps two sessions
/// established in one millisecond apart.
pub fn mint_runtime_session_id(seq: u64) -> String {
    let millis = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since_epoch| since_epoch.as_millis());
    let millis = u64::try_from(millis).unwrap_or(0);
    format!("{millis:016x}-{seq:016x}")
}

impl ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState {
    /// Record that an invocation established `session`, evicting the least recently written
    /// record once the store passes [`MAX_RUNTIME_SESSIONS`].
    ///
    /// The ONE write path for a runtime session: an invocation of a runtime is what
    /// establishes one, so the operation that serves an invocation records it here and
    /// every reader of a session reads these records.
    pub fn insert_runtime_session(&mut self, session: RuntimeSessionRecord) {
        let key = session_key(&session.agent_runtime_id, &session.runtime_session_id);
        self.runtime_sessions.insert(key, session);
        while self.runtime_sessions.len() > MAX_RUNTIME_SESSIONS {
            // The least recently written record gives way, with the key breaking a tie so
            // eviction is deterministic.
            let Some(oldest) = self
                .runtime_sessions
                .iter()
                .min_by(|left, right| {
                    (left.1.written_at, left.0.as_str()).cmp(&(right.1.written_at, right.0.as_str()))
                })
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.runtime_sessions.remove(&oldest);
        }
    }

    /// The session `runtime_session_id` names in `agent_runtime_id`, however it ended.
    pub fn runtime_session(
        &self,
        agent_runtime_id: &str,
        runtime_session_id: &str,
    ) -> Option<&RuntimeSessionRecord> {
        self.runtime_sessions
            .get(&session_key(agent_runtime_id, runtime_session_id))
    }

    /// The same session, to be written by the operation that ends it.
    pub fn runtime_session_mut(
        &mut self,
        agent_runtime_id: &str,
        runtime_session_id: &str,
    ) -> Option<&mut RuntimeSessionRecord> {
        self.runtime_sessions
            .get_mut(&session_key(agent_runtime_id, runtime_session_id))
    }
}

/// Every runtime session this plane holds, keyed by [`session_key`].
pub type RuntimeSessions = BTreeMap<String, RuntimeSessionRecord>;

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal names the qualifier the request addressed and the agent it
    /// addressed it on, and nothing else of the request.
    #[test]
    fn the_refusal_names_the_qualifier_and_the_agent() {
        let agent = control_plane::state::runtime_arn("us-east-1", "demo-1a2b3c4d5e");
        // (case, the qualifier the request carried)
        for (case, qualifier) in [
            ("the default alias", DEFAULT_RUNTIME_QUALIFIER),
            ("an alias the caller named", "prod"),
        ] {
            let stated = runtime_endpoint_not_found(qualifier, &agent);
            let expected = format!(
                "No endpoint or agent found with qualifier '{qualifier}' for agent '{agent}'"
            );
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a call addressed to a session that is not running names the SESSION the request
    /// carried and nothing else — not the agent, and not whether the session was stopped or
    /// never established.
    #[test]
    fn the_session_refusal_names_the_session_the_request_carried() {
        // (case, the `runtimeSessionId` the request carried in its header)
        for (case, session_id) in [
            (
                "a session id a caller chose",
                "session-id-of-at-least-thirty-three-characters",
            ),
            ("a minted session id", &mint_runtime_session_id(7)),
            ("the shortest id the shape admits", &"a".repeat(33)),
        ] {
            let stated = runtime_session_not_found(session_id);
            let expected = format!("Session {session_id} not found or has been terminated");
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a session is addressed by the runtime it runs in and the id it was invoked
    /// with, so one id in two runtimes is two sessions.
    #[test]
    fn a_session_is_addressed_by_its_runtime_and_its_id() {
        let mut store = ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState::default();
        let now = SystemTime::now();
        store.insert_runtime_session(RuntimeSessionRecord::started(
            "first-1a2b3c4d5e",
            DEFAULT_RUNTIME_QUALIFIER,
            "session-id-of-at-least-thirty-three-characters",
            now,
        ));

        // (case, the runtime asked about, whether a session is held for it)
        let rows: [(&str, &str, bool); 2] = [
            ("the runtime the session runs in", "first-1a2b3c4d5e", true),
            ("another runtime", "second-9z8y7x6w5v", false),
        ];
        for (case, runtime, expected) in rows {
            let held = store
                .runtime_session(runtime, "session-id-of-at-least-thirty-three-characters")
                .is_some();
            assert_eq!(
                held, expected,
                "case {case:?}: expected held={expected}, got {held}"
            );
        }
    }

    /// RULE: the status an agent answers with decides whether the invocation reports its
    /// answer or the agent's failure — every 2xx is an answer, everything else is the
    /// modelled runtime-client failure naming that status.
    #[test]
    fn only_a_two_hundred_class_answer_is_the_invocations_own() {
        // (case, the status the agent answered with, whether it is an answer)
        let rows: [(&str, u16, bool); 9] = [
            ("the bottom of the 2xx class", 200, true),
            ("a 2xx with no content", 204, true),
            ("the top of the 2xx class", 299, true),
            ("below the class", 199, false),
            ("a redirect", 302, false),
            ("a request the agent refused", 400, false),
            ("the recorded unprocessable answer", 422, false),
            ("the agent's own server error", 500, false),
            ("the agent reporting itself unavailable", 503, false),
        ];
        for (case, status, answered) in rows {
            let refusal = runtime_answer_refusal(status);
            assert_eq!(
                refusal.is_none(),
                answered,
                "case {case:?} ({status}): expected answered={answered}, got {refusal:?}"
            );
            if let Some(message) = refusal {
                assert_eq!(
                    message,
                    format!(
                        "Received error ({status}) from runtime. Please check your CloudWatch \
                         logs for more information."
                    ),
                    "case {case:?} ({status}): expected the sentence to name the agent's own \
                     status, got {message:?}"
                );
            }
        }
    }

    /// RULE: the `agentRuntimeArn` label takes the runtime's ARN or its `agentRuntimeId`,
    /// and an id addresses a runtime only together with the account the request names.
    #[test]
    fn an_agent_id_addresses_a_runtime_only_with_an_account() {
        const ARN: &str =
            "arn:aws:bedrock-agentcore:us-east-1:000000000000:runtime/demo-1a2b3c4d5e";
        // (case, the label the request carried, the account it named, whether it is refused)
        let rows: [(&str, &str, Option<&str>, bool); 5] = [
            ("an ARN, with no account named", ARN, None, false),
            ("an ARN, with an account named too", ARN, Some("000000000000"), false),
            (
                "an agent id and an account",
                "demo-1a2b3c4d5e",
                Some("000000000000"),
                false,
            ),
            ("an agent id and no account", "demo-1a2b3c4d5e", None, true),
            ("an agent id and an empty account", "demo-1a2b3c4d5e", Some(""), true),
        ];
        for (case, spelled, account, refused) in rows {
            let refusal = agent_runtime_target_refusal(spelled, account);
            assert_eq!(
                refusal.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {refusal:?}"
            );
            if let Some(message) = refusal {
                assert_eq!(
                    message, AGENT_ID_WITHOUT_ACCOUNT,
                    "case {case:?}: expected the account requirement, got {message:?}"
                );
            }
        }
    }
}
