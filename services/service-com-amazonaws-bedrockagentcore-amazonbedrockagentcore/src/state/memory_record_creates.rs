// SPDX-License-Identifier: CC0-1.0

//! The CREATE side of the long-term memory record plane: which entries of a batch create a
//! container takes, and what the batch reports for the ones it does not.
//!
//! `BatchCreateMemoryRecords` reports ONE OUTCOME PER ENTRY — `successfulRecords` and
//! `failedRecords`, both lists of `MemoryRecordOutput`, each outcome carrying a `status`
//! (`SUCCEEDED` / `FAILED`), the `requestIdentifier` the entry was tracked by and an
//! `errorCode` / `errorMessage` (source: smithy_query query="operation"
//! operation="BatchCreateMemoryRecords"). So an entry the container cannot take is not a
//! refusal of the call: it is reported under `failedRecords` and NOT stored, while every
//! other entry of the same request is stored and reported under `successfulRecords`. A
//! request whose every entry is refused is still answered — with an empty
//! `successfulRecords`.
//!
//! A refused entry's outcome names NO record: `memoryRecordId` identifies a record this
//! service holds, and an entry stored nowhere has none, so the member is absent from such an
//! outcome ([`crate::ops::types::FailedMemoryRecordOutput`]) rather than carried with a value
//! that identifies nothing.
//!
//! What a container cannot take ([`MemoryRecordCreateRefusal`]):
//!
//! * an entry that names no namespace at all — `namespaces` is `@required` and
//!   `@length(max: 1)`, so an empty list passes the request boundary while naming nothing to
//!   store the record under;
//! * an entry naming a `memoryStrategyId` that is not a strategy of the memory —
//!   "the ID of the memory strategy that defines how this memory record is grouped", and the
//!   strategies of a container are the CONTROL plane's ([`memory_strategy_ids`]), so a value
//!   naming none of them groups the record under nothing. An entry naming NO strategy is
//!   taken: such a record is grouped under the association AgentCore uses for memory a
//!   caller fills itself ([`super::CALLER_MANAGED_MEMORY_STRATEGY_ID`]);
//! * an entry whose `requestIdentifier` another entry of the SAME request already used —
//!   the identifier is how the response tracks each outcome, so two entries sharing one
//!   cannot both be reported. The FIRST entry with an identifier is the one that is taken.
//!
//! RECORDED: each of the three is returned in `failedRecords` with `status` `FAILED` while
//! the legal entries beside it are stored.

use std::collections::HashSet;

use ::service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control_plane;

use crate::ops::types::{FailedMemoryRecordOutput, MemoryRecordCreateInput};

use super::{
    normalize_memory_id, MEMORY_RECORD_NAMESPACE_FORM_ERROR_CODE, MEMORY_RECORD_STATUS_FAILED,
};

/// The `strategyId`s of the memory container `memory_id` names — every strategy it still
/// has, whatever status that strategy reports — read off the component that OWNS them.
///
/// A READ of the control plane's store: nothing of either plane's state is changed, and it
/// is taken and released BEFORE this service's own store, the lock order every reader of
/// another plane's store in this crate keeps.
///
/// `None` when that store cannot be reached at all, which a handler answers with a modelled
/// server error rather than by treating every strategy as unknown. An EMPTY list is a
/// container that has no strategy, which is a container every entry naming one is refused
/// against.
#[must_use]
pub fn memory_strategy_ids<Eng: Send + Sync + 'static>(
    engine: &Eng,
    memory_id: &str,
) -> Option<Vec<String>> {
    let control = control_plane::state::service_state(engine)?;
    let store = control.lock();
    let Some(memory) = store.memories.get(&normalize_memory_id(memory_id)) else {
        // A container the component that owns containers does not hold has no strategy;
        // whether the request is refused for the CONTAINER is the handler's own earlier
        // question.
        return Some(Vec::new());
    };
    Some(
        memory
            .live_strategies()
            .map(|strategy| strategy.strategy_id.clone())
            .collect(),
    )
}

/// The METADATA KEYS the memory container `memory_id` names has an index for — "metadata
/// keys to index for filtering" (source: smithy_query query="operation"
/// operation="CreateMemory", member `indexedKeys`) — read off the component that OWNS the
/// container's configuration.
///
/// A metadata filter is evaluated THROUGH that index, so a key the container does not index
/// cannot be filtered on; the keys are read here rather than kept in a copy, so a key an
/// update of the memory added is indexed for the very next read.
///
/// A READ of the control plane's store, taken and released BEFORE this service's own store,
/// the lock order every reader of another plane's store in this crate keeps. An EMPTY list
/// is a container that indexes nothing — including one the account does not hold and one
/// whose plane cannot be reached, neither of which indexes anything either.
#[must_use]
pub fn memory_indexed_keys<Eng: Send + Sync + 'static>(
    engine: &Eng,
    memory_id: &str,
) -> Vec<String> {
    let Some(control) = control_plane::state::service_state(engine) else {
        return Vec::new();
    };
    let store = control.lock();
    let Some(memory) = store.memories.get(&normalize_memory_id(memory_id)) else {
        return Vec::new();
    };
    memory
        .indexed_keys
        .iter()
        .flatten()
        .map(|indexed| indexed.key.clone())
        .collect()
}

/// Why a container cannot take one entry of a batch create, with the sentence the entry's
/// outcome reports and the status it reports under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryRecordCreateRefusal {
    /// `namespaces` named no namespace to store the record under.
    NoNamespace,
    /// `memoryStrategyId` named a strategy this memory does not have, which is named
    /// beside the strategy the entry asked for.
    UnknownStrategy {
        /// The `memoryStrategyId` the entry stated.
        strategy_id: String,
        /// The memory the entry was offered to, as the container is identified.
        memory_id: String,
    },
    /// Another entry of the same request already used this `requestIdentifier`.
    RepeatedRequestIdentifier(String),
}

impl MemoryRecordCreateRefusal {
    /// The sentence this entry's outcome reports: what about the entry the client has to
    /// change, with the values it stated as the only variable parts.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::NoNamespace => {
                "Namespaces list cannot be empty. At least one namespace is required.".to_string()
            }
            Self::UnknownStrategy {
                strategy_id,
                memory_id,
            } => format!(
                "Memory strategy id: {strategy_id} does not exist for memory {memory_id}."
            ),
            Self::RepeatedRequestIdentifier(request_identifier) => {
                format!("Duplicate request identifier: {request_identifier}")
            }
        }
    }

    /// The `errorCode` this entry's outcome carries: the HTTP status of the condition it
    /// reports, which is the class a single-record call stating the same thing would be
    /// refused with — a value the service does not accept (400), a resource the request
    /// named that does not exist (404), or a collision with another entry of the same
    /// request (409).
    #[must_use]
    pub fn error_code(&self) -> i32 {
        match self {
            Self::NoNamespace => MEMORY_RECORD_NAMESPACE_FORM_ERROR_CODE,
            Self::UnknownStrategy { .. } => MEMORY_RECORD_ENTRY_NOT_FOUND_ERROR_CODE,
            Self::RepeatedRequestIdentifier(_) => MEMORY_RECORD_ENTRY_CONFLICT_ERROR_CODE,
        }
    }
}

/// The `errorCode` an entry naming a resource the memory does not have carries: the status
/// of the `ResourceNotFoundException` class.
pub const MEMORY_RECORD_ENTRY_NOT_FOUND_ERROR_CODE: i32 = 404;

/// The `errorCode` an entry that collides with another entry of the same request carries:
/// the status of the `ConflictException` class.
pub const MEMORY_RECORD_ENTRY_CONFLICT_ERROR_CODE: i32 = 409;

/// Why the container cannot take `record`, and `None` for an entry it takes.
///
/// `strategy_ids` are the strategies the memory has ([`memory_strategy_ids`]) and
/// `identifiers_taken` the `requestIdentifier`s the entries BEFORE this one in the same
/// request already used, so the first entry carrying an identifier is the one that is taken
/// and every repeat of it is refused. `memory_id` is the container the entries were offered
/// to, which the strategy refusal names.
#[must_use]
pub fn memory_record_create_refusal(
    record: &MemoryRecordCreateInput,
    memory_id: &str,
    strategy_ids: &[String],
    identifiers_taken: &HashSet<String>,
) -> Option<MemoryRecordCreateRefusal> {
    if identifiers_taken.contains(&record.request_identifier) {
        return Some(MemoryRecordCreateRefusal::RepeatedRequestIdentifier(
            record.request_identifier.clone(),
        ));
    }
    if record.namespaces.is_empty() {
        return Some(MemoryRecordCreateRefusal::NoNamespace);
    }
    match record.memory_strategy_id.as_deref() {
        // An entry that names no strategy is grouped under the caller-managed association,
        // so there is nothing to resolve.
        None => None,
        Some(named) if strategy_ids.iter().any(|held| held == named) => None,
        Some(named) => Some(MemoryRecordCreateRefusal::UnknownStrategy {
            strategy_id: named.to_string(),
            memory_id: memory_id.to_string(),
        }),
    }
}

/// The per-record outcome a batch create reports for an entry the container did not take.
///
/// It is tracked by the `requestIdentifier` the entry carried — that is how a client tells
/// which of the entries it listed was refused — and names NO record: the entry was written
/// nowhere, so there is no record for the outcome to identify, and the outcome carries no
/// `memoryRecordId` member at all ([`FailedMemoryRecordOutput`]).
#[must_use]
pub fn memory_record_create_failed_outcome(
    request_identifier: &str,
    refusal: &MemoryRecordCreateRefusal,
) -> FailedMemoryRecordOutput {
    FailedMemoryRecordOutput {
        status: MEMORY_RECORD_STATUS_FAILED.to_string(),
        request_identifier: Some(request_identifier.to_string()),
        // The condition each refusal reports has its own class, and the per-record code is
        // that class's status.
        error_code: Some(refusal.error_code()),
        error_message: Some(refusal.message()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{MemoryContent, MemoryRecordCreateInput};

    /// One entry, with the members the refusals read.
    fn entry(
        request_identifier: &str,
        namespaces: &[&str],
        memory_strategy_id: Option<&str>,
    ) -> MemoryRecordCreateInput {
        MemoryRecordCreateInput {
            request_identifier: request_identifier.to_string(),
            namespaces: namespaces.iter().map(|&name| name.to_string()).collect(),
            content: MemoryContent::Text("remembered".to_string()),
            timestamp: ::aws_smithy_types::DateTime::from_secs(1_700_000_000),
            memory_strategy_id: memory_strategy_id.map(str::to_string),
            metadata: None,
        }
    }

    /// RULE: an entry is taken unless it names no namespace, names a strategy the memory
    /// does not have, or repeats an identifier an earlier entry of the same request used.
    #[test]
    fn only_an_entry_the_container_cannot_take_is_refused() {
        const MEMORY: &str = "fixture-memory-0123456789";
        let strategies = vec!["userPreference-abc123".to_string(), "sem-9z8y7x".to_string()];
        let taken: HashSet<String> = ["already-used".to_string()].into_iter().collect();

        // (case, the entry, why it cannot be taken)
        let rows: [(&str, MemoryRecordCreateInput, Option<MemoryRecordCreateRefusal>); 7] = [
            ("one namespace and no strategy", entry("a", &["/kitchen/"], None), None),
            (
                "a strategy the memory has",
                entry("b", &["/kitchen/"], Some("sem-9z8y7x")),
                None,
            ),
            (
                "a bare namespace, which is stored normalized rather than refused",
                entry("c", &["kitchen/recipes"], None),
                None,
            ),
            (
                "no namespace at all",
                entry("d", &[], None),
                Some(MemoryRecordCreateRefusal::NoNamespace),
            ),
            (
                "a strategy the memory does not have",
                entry("e", &["/kitchen/"], Some("ghost-0000000000")),
                Some(MemoryRecordCreateRefusal::UnknownStrategy {
                    strategy_id: "ghost-0000000000".to_string(),
                    memory_id: MEMORY.to_string(),
                }),
            ),
            (
                "an identifier an earlier entry used",
                entry("already-used", &["/kitchen/"], None),
                Some(MemoryRecordCreateRefusal::RepeatedRequestIdentifier(
                    "already-used".to_string(),
                )),
            ),
            (
                "an identifier an earlier entry used, on an otherwise bad entry",
                entry("already-used", &[], Some("ghost-0000000000")),
                Some(MemoryRecordCreateRefusal::RepeatedRequestIdentifier(
                    "already-used".to_string(),
                )),
            ),
        ];
        for (case, record, expected) in rows {
            let refusal = memory_record_create_refusal(&record, MEMORY, &strategies, &taken);
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    /// RULE: each refusal reports the class of the condition it states — a refused value, a
    /// resource the entry named that does not exist, a collision with another entry of the
    /// same request — and names the values the entry stated.
    #[test]
    fn each_refusal_reports_its_own_class_and_values() {
        // (case, the refusal, the status it reports, the sentence it reports)
        let rows = [
            (
                "no namespace",
                MemoryRecordCreateRefusal::NoNamespace,
                400,
                "Namespaces list cannot be empty. At least one namespace is required.".to_string(),
            ),
            (
                "a strategy the memory does not have",
                MemoryRecordCreateRefusal::UnknownStrategy {
                    strategy_id: "ghost-0000000000".to_string(),
                    memory_id: "fixture-memory-0123456789".to_string(),
                },
                404,
                "Memory strategy id: ghost-0000000000 does not exist for memory \
                 fixture-memory-0123456789."
                    .to_string(),
            ),
            (
                "a repeated request identifier",
                MemoryRecordCreateRefusal::RepeatedRequestIdentifier("draft-a".to_string()),
                409,
                "Duplicate request identifier: draft-a".to_string(),
            ),
        ];
        for (case, refusal, status, sentence) in rows {
            assert_eq!(
                (refusal.error_code(), refusal.message()),
                (status, sentence.clone()),
                "case {case:?}: expected ({status}, {sentence:?}), got ({}, {:?})",
                refusal.error_code(),
                refusal.message()
            );
        }
    }

    /// RULE: a refused entry's outcome is tracked by its identifier, reports FAILED, and
    /// names no record.
    #[test]
    fn a_refused_entrys_outcome_names_no_record() {
        let refusal = MemoryRecordCreateRefusal::NoNamespace;
        let outcome = memory_record_create_failed_outcome("draft-a", &refusal);
        assert_eq!(
            (
                outcome.status.as_str(),
                outcome.request_identifier.as_deref(),
                outcome.error_code,
            ),
            ("FAILED", Some("draft-a"), Some(400)),
            "expected a FAILED outcome tracked by the entry's identifier, got {outcome:?}"
        );
        assert_eq!(
            outcome.error_message,
            Some(refusal.message()),
            "expected the refusal's own sentence, got {:?}",
            outcome.error_message
        );
    }
}
