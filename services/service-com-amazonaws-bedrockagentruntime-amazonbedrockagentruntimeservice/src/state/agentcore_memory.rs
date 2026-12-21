// SPDX-License-Identifier: CC0-1.0

//! The AGENTCORE MEMORY an agentic retrieval uses: the short-term session whose history it
//! restores and continues, and the long-term records the agent may retrieve from.
//!
//! A memory resource belongs to Amazon Bedrock AgentCore, not to this plane: the CONTROL
//! plane creates and deletes one, and the DATA plane holds the events of its sessions and
//! the records its extraction derived. So nothing about a memory is kept here. This module
//! is the one place this service reaches those two stores from, and it reaches them the way
//! every other cross-plane reader in this crate does — through the owning service's own
//! `state` accessors, so what a retrieval restores is exactly what that plane's `ListEvents`
//! reports and what it persists is an event that plane's own listing hands back.
//!
//! Four things one retrieval needs, each held once:
//!
//! * WHICH memory it names ([`resolve_active_memory`]). A container exists only because
//!   the control plane minted it, so existence is read from the shared record that plane
//!   writes and the DATA plane already resolves every write against, and the status comes
//!   from the control plane's own record: the member is documented as naming a resource that
//!   "must exist in your account and be in the ACTIVE state".
//! * WHETHER the caller may read and write it ([`memory_resource_arn`] and the action
//!   constants below). The actions are AgentCore's own, on the memory container, so a
//!   statement granting an agent `bedrock-agentcore:ListEvents` on one container is what
//!   lets a retrieval bound to that container's session run.
//! * WHAT the session holds ([`restore_session`]) and what the long-term namespaces hold
//!   ([`remembered_records`]), both read from the AgentCore DATA plane.
//! * WHAT the retrieval leaves behind ([`persist_turn`]): one event carrying the question
//!   and the generated answer, written into that same store, so the next restore — and the
//!   caller's own `ListEvents` — sees the turn.
//!
//! LOCK ORDER: each function takes ONE store at a time and releases it before taking
//! another, which is the order every reader of another plane's store in this crate keeps.

use std::time::SystemTime;

use ::service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore::ops::types as memory_types;
use ::service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore::state as memory_state;
use ::service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::state as memory_control;

use crate::ops::types::{
    AgenticRetrieveMemoryMetadataFilter, AgenticRetrieveMemoryMetadataFilterLeft,
    AgenticRetrieveMemoryMetadataFilterRight, AgenticRetrieveMemoryMetadataValue,
    AgenticRetrieveMemoryRetrievalConfig,
};

/// The AgentCore action a retrieval bound to a SESSION performs: it reads that session's
/// events to restore its history, which is the read `bedrock-agentcore:ListEvents` grants.
pub const LIST_EVENTS_ACTION: &str = "ListEvents";

/// The AgentCore action a retrieval performs when it PERSISTS the turn: appending the
/// question and the answer to the bound session is one `CreateEvent` on that session.
pub const CREATE_EVENT_ACTION: &str = "CreateEvent";

/// The AgentCore action a retrieval from LONG-TERM memory performs: ranking the records of
/// the namespaces it names is one `RetrieveMemoryRecords` on the container.
pub const RETRIEVE_MEMORY_RECORDS_ACTION: &str = "RetrieveMemoryRecords";

/// The `Role` an AgentCore event records for the QUESTION of a persisted turn
/// (`smithy_query(query="shape",shape="Role",model_path="services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json")`
/// -> ASSISTANT, USER, TOOL, OTHER).
pub const USER_ROLE: &str = "USER";

/// See [`USER_ROLE`]: the role such an event records for the generated ANSWER.
pub const ASSISTANT_ROLE: &str = "ASSISTANT";

/// The IAM action one of those reads or writes asks about: AgentCore's own `arnNamespace`
/// ([`memory_state::ARN_SERVICE`]) and the operation's name, so a statement scoped to that
/// service's actions covers what a retrieval does to a memory and nothing outside it.
#[must_use]
pub fn memory_action(operation: &str) -> String {
    format!("{}:{operation}", memory_state::ARN_SERVICE)
}

/// The resource such a statement names: the memory container the `memoryId` addresses, in
/// the ARN spelling the CONTROL plane mints for it ([`memory_state::memory_arn`]), so this
/// plane and the AgentCore planes judge one container by the same resource.
///
/// Built from the request alone, so the decision is taken before — and independently of —
/// whether the container exists.
#[must_use]
pub fn memory_resource_arn(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    memory_id: &str,
) -> String {
    memory_state::memory_arn(&crate::state::request_region(ctx), memory_id)
}

/// Why the memory a retrieval names cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryRefusal {
    /// The shared engine does not carry the AgentCore stores at all, so nothing can be said
    /// about the memory — answered with a modelled server error, never with a not-found.
    StoreUnavailable,
    /// The account holds no memory of that identifier: one never created, or one whose
    /// deletion has been accepted.
    NotFound,
    /// The account holds it, and it is not usable yet or not usable any more: the status
    /// the control plane reports for it right now.
    NotActive(String),
    /// The read the leg asks for cannot be evaluated as asked — a selection past what the
    /// plane that evaluates it accepts — carrying that plane's own sentence for it.
    UnevaluableSelection(String),
}

/// The memory `memory_id` names, resolved for a retrieval that is about to use it.
///
/// Two reads, in the order the AgentCore planes themselves keep: the container exists only
/// because the control plane created it, so EXISTENCE comes from the record that plane
/// writes for the data plane ([`memory_state::holds_memory`]) — a container whose deletion
/// has been accepted is no longer held, which is what makes a deleted memory a missing one
/// rather than a request fault. Its STATUS then comes from the control plane's own record,
/// because the member is documented as naming a resource that "must exist in your account
/// and be in the ACTIVE state", and a container the clock still owes its transition is not
/// one a retrieval can read.
///
/// READ-ONLY: neither plane's state is changed by resolving a memory.
pub fn resolve_active_memory<Eng: Send + Sync + 'static>(
    engine: &Eng,
    memory_id: &str,
) -> Result<(), MemoryRefusal> {
    match memory_state::holds_memory(engine, memory_id) {
        None => return Err(MemoryRefusal::StoreUnavailable),
        Some(false) => return Err(MemoryRefusal::NotFound),
        Some(true) => {}
    }
    let Some(control) = memory_control::service_state(engine) else {
        return Err(MemoryRefusal::StoreUnavailable);
    };
    let now = SystemTime::now();
    let store = control.lock();
    // The container is held, so the account has one; a control-plane record the id does not
    // resolve to states no status for it, and the record the account holds is what decides.
    let Some(record) = store.memories.get(&memory_state::normalize_memory_id(memory_id)) else {
        return Ok(());
    };
    let status = record.status_at(now);
    if status != memory_control::MEMORY_STATUS_ACTIVE {
        return Err(MemoryRefusal::NotActive(status.to_string()));
    }
    Ok(())
}

/// The `ResourceNotFoundException` message a retrieval naming a memory the account does not
/// hold is refused with.
///
/// The OWNING plane's own sentence for that resource
/// ([`memory_state::resource_not_found_message`]): a memory container belongs to AgentCore,
/// so a caller reads the same account of a container that is not there whichever surface it
/// asked — this one or the AgentCore API itself. The identifier the request carried fills the
/// one variable part.
#[must_use]
pub fn memory_not_found_message(memory_id: &str) -> String {
    memory_state::resource_not_found_message(memory_state::NotFoundResource::Memory, memory_id)
}

/// The `ValidationException` message a retrieval naming a memory that is not ACTIVE is
/// refused with: the state the member requires, as the model words that requirement, and the
/// state the memory is really in.
///
/// The fixed text is the member's own documented requirement
/// (`smithy_query(query="shape",shape="AgenticRetrieveMemoryConfiguration")`: `memoryId` "The
/// resource must exist in your account and be in the ACTIVE state"); the two variable parts
/// are read from the request and from the owning plane's state — the identifier the request
/// carried, and the status the control plane reports for it.
#[must_use]
pub fn memory_not_active_message(memory_id: &str, status: &str) -> String {
    format!(
        "The AgentCore Memory resource {memory_id} must exist in your account and be in the \
         {} state; it is in the {status} state.",
        memory_control::MEMORY_STATUS_ACTIVE
    )
}

/// One turn of a restored session: who said it, and what was said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoredTurn {
    /// The `Role` the AgentCore event recorded for the message (`USER`, `ASSISTANT`, …),
    /// exactly as that plane stored it.
    pub role: String,
    /// The text of the message.
    pub text: String,
}

/// One EVENT of a restored session: the event the AgentCore data plane holds, and the
/// conversational messages it carries.
///
/// A restore is counted in EVENTS, because an event is what the session is made of — one
/// event carries a whole turn of messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoredEvent {
    /// The event, as that plane addresses it.
    pub event_id: String,
    /// Its conversational messages, in the order the event carries them.
    pub turns: Vec<RestoredTurn>,
}

/// The history of the session `actor_id`/`session_id` holds in the container `memory_id`,
/// oldest event first.
///
/// What a restore reads is what the AgentCore DATA plane's own listing of that session
/// reports: the CONVERSATIONAL messages of its events, in the order they occurred (the same
/// total order that listing pages by, read oldest-first because a conversation is restored
/// in the order it was held). An event carrying JSON or binary content carries no message of
/// a conversation, so it restores none.
///
/// A session the container holds nothing for restores NO event and is not a missing
/// resource: a session comes into being with its first event, exactly as that plane answers
/// a listing of one.
///
/// How MUCH of the session one retrieval restores is bounded by this service, because the
/// caller chooses how large the session is: the most recent [`MAX_RESTORED_EVENTS`] events,
/// and the messages of them that fit in [`MAX_RESTORED_CHARACTERS`]. So a session grown by
/// one caller cannot size what a later retrieval reads, builds and reports.
///
/// READ-ONLY.
pub fn restore_session<Eng: Send + Sync + 'static>(
    engine: &Eng,
    memory_id: &str,
    actor_id: &str,
    session_id: &str,
) -> Result<Vec<RestoredEvent>, MemoryRefusal> {
    let Some(state) = memory_state::service_state(engine) else {
        return Err(MemoryRefusal::StoreUnavailable);
    };
    let store = state.lock();
    let Some(session) = store.session(memory_id, actor_id, session_id) else {
        return Ok(Vec::new());
    };
    let mut events: Vec<&memory_state::StoredEvent> = session.events.iter().collect();
    events.sort_by_key(|event| event.order_key());
    // The most RECENT events are the conversation the retrieval continues, so the window is
    // taken from the end and then read in the order the conversation was held.
    let first = events.len().saturating_sub(MAX_RESTORED_EVENTS);
    let mut budget = MAX_RESTORED_CHARACTERS;
    let mut restored: Vec<RestoredEvent> = Vec::new();
    for event in events.drain(first..) {
        let mut turns: Vec<RestoredTurn> = Vec::new();
        let mut exhausted = false;
        for payload in &event.payload {
            let memory_types::PayloadType::Conversational(conversational) = payload else {
                // A JSON or binary payload is no message of a conversation.
                continue;
            };
            let memory_types::Content::Text(text) = &conversational.content;
            let characters = text.chars().count();
            if characters > budget {
                exhausted = true;
                break;
            }
            budget -= characters;
            turns.push(RestoredTurn {
                role: conversational.role.clone(),
                text: text.clone(),
            });
        }
        if !turns.is_empty() {
            restored.push(RestoredEvent {
                event_id: event.event_id.clone(),
                turns,
            });
        }
        if exhausted {
            // The budget is spent: the restore stops where it stopped, so what it reports
            // having read is what it really read.
            break;
        }
    }
    Ok(restored)
}

/// The most events of a bound session one retrieval restores.
///
/// An EMULATOR ceiling, not an AWS quota: a session holds as many events as its caller wrote
/// into it, and this is what keeps the work and the response of ONE retrieval from growing
/// with that. It sits far above the handful of turns a conversation this operation continues
/// carries, so no restore of a real session is cut short by it.
pub const MAX_RESTORED_EVENTS: usize = 100;

/// The most characters of conversation one restore reads, read the same way as
/// [`MAX_RESTORED_EVENTS`]: one message of a session may carry up to the 100,000 characters
/// `MemoryContent$text` admits, so the number of events alone does not bound the size.
pub const MAX_RESTORED_CHARACTERS: usize = 100_000;

/// One long-term memory record a retrieval read, as this plane reports it.
#[derive(Debug, Clone)]
pub struct RememberedRecord {
    /// How relevant the record's content is to the query, in `[0, 1]`, as the AgentCore
    /// plane's own ranking measured it.
    pub score: f64,
    /// The record's remembered content.
    pub text: String,
    /// The record itself, which is how the AgentCore plane addresses it.
    pub record_id: String,
    /// The extraction strategy the record was derived under.
    pub strategy_id: String,
}

/// ONE long-term read the agent made: the namespace the request asked it to read, and the
/// records that read returned.
///
/// The namespace is kept as the REQUEST supplied it, which is how the model says such a read
/// reports the scope it ran over (`AgenticRetrieveMemoryRetrieveDetails$namespace`: "the
/// namespace prefix retrieved from, as supplied in the request"), rather than in the
/// canonical form the records are stored under.
#[derive(Debug, Clone)]
pub struct RememberedRead {
    /// The namespace or namespace hierarchy the request named, as it named it.
    pub namespace: String,
    /// What the read returned, most relevant first.
    pub records: Vec<RememberedRecord>,
}

/// The records the long-term `configs` of a retrieval ask for, ranked against `query`, most
/// relevant first.
///
/// The ranking is the OWNING plane's own (`RetrieveMemoryRecords`' ranking over the
/// container's records), so an agent's long-term read and a caller's own
/// `RetrieveMemoryRecords` cannot disagree about what a namespace holds or how relevant a
/// record is. What this adds is only the scope the retrieval named: the namespace or the
/// namespace hierarchy, the strategy when it named one, and the metadata expressions, each
/// handed to that plane's own selection.
///
/// How many records one such read reports is the number a retriever of this operation
/// reports by default ([`crate::state::knowledge_base_retrieval::DEFAULT_NUMBER_OF_RESULTS`]):
/// the agent composes the read itself, and reading a memory as deeply as a knowledge base
/// keeps one source from outweighing another.
///
/// The one write on its path is the owning plane materialising the long-term extraction its
/// own clock had already made due, which is owed at the same instant whether or not anybody
/// retrieved, and the record expiries that clock has already run out — the same two writes
/// that plane's own search makes before it ranks.
pub fn remembered_records<Eng: Send + Sync + 'static>(
    engine: &Eng,
    memory_id: &str,
    query: &str,
    configs: &[AgenticRetrieveMemoryRetrievalConfig],
) -> Result<Vec<RememberedRead>, MemoryRefusal> {
    // What each read SELECTS, built and checked before any store is taken: a selection the
    // owning plane cannot evaluate as asked — its own ceiling on how many metadata
    // expressions one read may carry among them ([`MAX_MEMORY_METADATA_FILTERS`]) — is
    // refused rather than walked, so no caller-chosen factor reaches the record scan and none
    // of that work ever runs while that plane's store is held.
    let scopes: Vec<(Option<&str>, Vec<memory_types::MemoryMetadataFilterExpression>)> = configs
        .iter()
        .map(|config| {
            // BOTH namespace members of this request select a PREFIX of the namespaces the
            // records are stored under — `namespace` names the prefix "memory records in
            // namespaces that start with" it, and `namespacePath` the parent hierarchy "all
            // memory records whose namespace falls under" it — so each is handed to the
            // owning plane's own prefix selection, which compares the canonical form of both
            // sides. The model states them as alternatives ("You must specify either
            // namespace or namespacePath"), so the one the request named is the one that
            // narrows.
            let prefix = config
                .namespace
                .as_deref()
                .or(config.namespace_path.as_deref());
            (prefix, memory_filters(config))
        })
        .collect();
    // Which metadata keys the container INDEXES, read off the plane that owns its
    // configuration: a metadata filter is evaluated through that index, so a read filtering on
    // a key the container does not index is refused by the owning plane's own rule rather than
    // answered from a scan a real filter would not have made.
    let indexed_keys = memory_state::memory_indexed_keys(engine, memory_id);
    for (prefix, filters) in &scopes {
        memory_state::MemoryRecordSelection {
            namespace: None,
            namespace_path: *prefix,
            memory_strategy_id: None,
            metadata_filters: filters,
        }
        .checked(&indexed_keys)
        .map_err(MemoryRefusal::UnevaluableSelection)?;
    }

    // The strategies come from the CONTROL plane that owns them, read and released before
    // the data plane's store is taken.
    let strategies = memory_state::memory_extraction_strategies(engine, memory_id);
    let Some(state) = memory_state::service_state(engine) else {
        return Err(MemoryRefusal::StoreUnavailable);
    };
    let now = SystemTime::now();
    let mut store = state.lock();
    store.settle_long_term_extraction(memory_id, &strategies, now);
    store.expire_memory_records(now);

    let mut reads: Vec<RememberedRead> = Vec::new();
    for (config, (prefix, filters)) in configs.iter().zip(&scopes) {
        let selection = memory_state::MemoryRecordSelection {
            namespace: None,
            namespace_path: *prefix,
            memory_strategy_id: config.strategy_id.as_deref(),
            metadata_filters: filters,
        };
        let ranked = store.retrieved_memory_records(
            memory_id,
            &memory_state::MemoryRecordSearch {
                selection,
                search_query: query,
                top_k: crate::state::knowledge_base_retrieval::DEFAULT_NUMBER_OF_RESULTS,
            },
        );
        reads.push(RememberedRead {
            namespace: prefix.unwrap_or_default().to_string(),
            records: ranked
                .into_iter()
                .map(|scored| RememberedRecord {
                    score: scored.score,
                    text: scored.record.content_text().to_string(),
                    record_id: scored.record.memory_record_id.clone(),
                    strategy_id: scored.record.memory_strategy_id.clone(),
                })
                .collect(),
        });
    }
    Ok(reads)
}

/// The most metadata expressions one long-term read may narrow by, as the plane that
/// EVALUATES them states it ([`memory_state::MAX_MEMORY_METADATA_FILTERS`]): the work one
/// read does is its expressions times the container's records, so the figure is that plane's
/// and this service refuses a read past it rather than handing it over.
pub const MAX_MEMORY_METADATA_FILTERS: usize = memory_state::MAX_MEMORY_METADATA_FILTERS;

/// The metadata expressions one long-term configuration narrows its read by, as the OWNING
/// plane's own filter shape.
///
/// The model documents the member as carrying expressions "in the form accepted by the
/// AgentCore Memory RetrieveMemoryRecords operation", so each one is carried across member
/// for member rather than evaluated here: the plane that holds the records is the one that
/// evaluates what they satisfy.
fn memory_filters(
    config: &AgenticRetrieveMemoryRetrievalConfig,
) -> Vec<memory_types::MemoryMetadataFilterExpression> {
    config
        .metadata_filters
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(memory_filter)
        .collect()
}

/// One such expression, carried across.
fn memory_filter(
    filter: &AgenticRetrieveMemoryMetadataFilter,
) -> memory_types::MemoryMetadataFilterExpression {
    let AgenticRetrieveMemoryMetadataFilterLeft::metadataKey(key) = &filter.left;
    memory_types::MemoryMetadataFilterExpression {
        left: memory_types::MemoryRecordLeftExpression::metadataKey(key.clone()),
        operator: filter.operator.clone(),
        right: filter.right.as_ref().map(|right| {
            let AgenticRetrieveMemoryMetadataFilterRight::metadataValue(value) = right;
            memory_types::MemoryRecordRightExpression::metadataValue(match value {
                AgenticRetrieveMemoryMetadataValue::stringValue(value) => {
                    memory_types::MemoryRecordMetadataValue::stringValue(value.clone())
                }
                AgenticRetrieveMemoryMetadataValue::stringListValue(values) => {
                    memory_types::MemoryRecordMetadataValue::stringListValue(values.clone())
                }
                AgenticRetrieveMemoryMetadataValue::numberValue(value) => {
                    memory_types::MemoryRecordMetadataValue::numberValue(*value)
                }
                AgenticRetrieveMemoryMetadataValue::dateTimeValue(value) => {
                    memory_types::MemoryRecordMetadataValue::dateTimeValue(*value)
                }
            })
        }),
    }
}

/// Append the turn `question`/`answer` to the session `actor_id`/`session_id` of the
/// container `memory_id`, and answer the `eventId` the AgentCore plane minted for it.
///
/// ONE event carrying both messages, which is what the member documents a persisted turn as:
/// "the question and the agent-generated answer are persisted to the session as a single
/// event". It is written into the AgentCore DATA plane's own store, through that plane's own
/// insert, so the event a later `ListEvents`, `GetEvent` or restore reports is this very
/// event — including the long-term extraction its messages are queued for, which that store
/// arms for every event it holds.
///
/// Nothing here mints an identifier of its own: the `eventId` is the one that plane's mint
/// gives an event of that instant.
pub fn persist_turn<Eng: Send + Sync + 'static>(
    engine: &Eng,
    memory_id: &str,
    actor_id: &str,
    session_id: &str,
    question: &str,
    answer: &str,
) -> Result<String, MemoryRefusal> {
    let Some(state) = memory_state::service_state(engine) else {
        return Err(MemoryRefusal::StoreUnavailable);
    };
    let now = SystemTime::now();
    let occurred_at = ::aws_smithy_types::DateTime::from(now);
    let mut store = state.lock();
    let seq = store.next_seq();
    let stored = memory_state::StoredEvent {
        event_id: memory_state::mint_event_id(occurred_at, seq),
        memory_id: memory_state::normalize_memory_id(memory_id),
        actor_id: actor_id.to_string(),
        session_id: session_id.to_string(),
        event_timestamp: occurred_at,
        payload: vec![
            conversational_message(USER_ROLE, question),
            conversational_message(ASSISTANT_ROLE, answer),
        ],
        // The turn continues the session's own thread, which is the thread an event of a
        // session that names no branch sits on.
        branch: memory_state::default_branch(),
        metadata: None,
        extraction_mode: None,
        extraction_config: None,
        extraction_due_at: now + memory_state::LONG_TERM_EXTRACTION_SPAN,
        seq,
    };
    let event_id = stored.event_id.clone();
    // No `clientToken`: this write is not a call of the AgentCore API, so there is no token
    // of one for a replay to find it by.
    store.insert_event(stored, None);
    Ok(event_id)
}

/// One message of a persisted turn, as the AgentCore payload union carries a conversational
/// message.
fn conversational_message(role: &str, text: &str) -> memory_types::PayloadType {
    memory_types::PayloadType::Conversational(memory_types::Conversational {
        content: memory_types::Content::Text(text.to_string()),
        role: role.to_string(),
    })
}
