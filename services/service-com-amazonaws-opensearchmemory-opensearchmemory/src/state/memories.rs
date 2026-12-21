// SPDX-License-Identifier: CC0-1.0

//! The memories a space holds: the records `CreateMemory` writes and `GetMemory` reads.
//!
//! A memory belongs to one strategy the space declares, to one actor and to one session,
//! and the service owns four things about it: its id, the session id when the request
//! names none, its type (which comes from the strategy, not from the request) and when it
//! becomes readable. The clock owes two moves on every record here, both materialised by
//! [`Space::settle_memories`] rather than waited for: a freshly written memory becomes
//! readable once indexing is due, and a memory past its expiry is purged.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use ::aws_smithy_types::DateTime;

use crate::ops::types::{
    CreateMemoryDetail, Memory, MemorySearchSummary, MemoryStrategy, ResourceNotFoundException,
    StrategySelector, SystemMetadata, ValidationException,
};

use super::{epoch_millis_of, invalid_field, push_field, Space, SpaceStatus};

/// The `resourceType` a refusal about a memory carries: the service's own capitalised
/// type name, as the type token of every refusal of this service is spelled.
pub const MEMORY_RESOURCE_TYPE: &str = "Memory";

/// Milliseconds in one day, the unit `memoryExpiryDays` counts in.
pub const MILLIS_PER_DAY: i64 = 24 * 60 * 60 * 1000;

/// The most memories ONE space holds at once. The emulator's own ceiling, so a caller
/// looping `CreateMemory` cannot grow the shared store without bound.
pub const MAX_MEMORIES_PER_SPACE: usize = 1_000;

/// The longest a strategy name may be where an operation NAMES the strategy a memory
/// belongs to: `CreateMemory`'s `name` doc, "The name must be 1 to 64 characters: letters,
/// digits, periods, hyphens, and underscores, starting with a letter or digit."
///
/// The shape itself allows 1 to 255, so a longer name reaches a handler and is refused
/// here rather than at the boundary.
pub const MAX_STRATEGY_NAME_LEN: usize = 64;

/// One stored memory of a space.
#[derive(Debug, Clone)]
pub struct StoredMemory {
    pub memory_id: String,
    pub space_id: String,
    pub actor_id: String,
    /// The session the memory belongs to: the one the request named, or the one the
    /// service generated for it.
    pub session_id: String,
    /// The name of the strategy the memory was written to, exactly as the space declares
    /// it.
    pub strategy_name: String,
    /// The memory's type, taken from that strategy: `CreateMemory`'s `name` doc, "the
    /// memory's type comes from that strategy".
    pub memory_type: String,
    /// The memory text, "stored and embedded as provided".
    pub content: String,
    pub metadata: BTreeMap<String, String>,
    pub created_at_millis: i64,
    /// When the memory was last written. "`updatedAt` equals `createdAt` for a memory
    /// that has never been updated."
    pub updated_at_millis: i64,
    /// When indexing is due, while it has not been materialised yet.
    ///
    /// `CreateMemory`'s doc: "The operation returns before the memory is searchable. The
    /// returned memoryId is final, but until the memory is indexed, GetMemory,
    /// UpdateMemory, and DeleteMemory return ResourceNotFoundException for it." Nothing
    /// sleeps for it: the due instant lives here and [`Space::settle_memories`]
    /// materialises the move once the clock has passed it.
    pub pending_index: Option<SystemTime>,
    /// When this memory expires, from the space's `memoryExpiryDays` as it stood when the
    /// memory was written. `None` for a space that keeps its memories forever.
    pub expires_at_millis: Option<i64>,
    /// Where this memory falls in its space's creation order, which breaks the tie when
    /// two memories carry the same timestamp.
    pub seq: u64,
}

impl StoredMemory {
    /// Whether the memory has finished indexing, which is what makes it readable.
    pub fn is_indexed(&self) -> bool {
        self.pending_index.is_none()
    }

    /// The metadata as the wire map. Present but empty for a memory that carries none:
    /// the member's own doc says it "May be empty".
    pub fn metadata_map(&self) -> Option<std::collections::HashMap<String, String>> {
        Some(
            self.metadata
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        )
    }

    /// The provenance block every memory projection carries: "the owning actor and
    /// session, and when it was created and last updated".
    pub fn system_metadata(&self) -> SystemMetadata {
        SystemMetadata {
            actor_id: Some(self.actor_id.clone()),
            session_id: Some(self.session_id.clone()),
            created_at: Some(DateTime::from_millis(self.created_at_millis)),
            updated_at: Some(DateTime::from_millis(self.updated_at_millis)),
        }
    }

    /// The `CreateMemoryDetail` `CreateMemory` answers: the stored record's identifiers.
    pub fn detail(&self) -> CreateMemoryDetail {
        CreateMemoryDetail {
            memory_id: self.memory_id.clone(),
            space_id: self.space_id.clone(),
            name: self.strategy_name.clone(),
            actor_id: self.actor_id.clone(),
            session_id: self.session_id.clone(),
        }
    }
}

impl Space {
    /// Whether this space accepts new memories: only a space that finished provisioning
    /// does, the same rule its events follow.
    pub fn accepts_memories(&self) -> bool {
        self.status == SpaceStatus::Active
    }

    /// Whether this space still serves reads of its memories. A space that has not
    /// finished provisioning holds none, and one being deleted no longer serves what it
    /// holds.
    pub fn serves_memories(&self) -> bool {
        matches!(self.status, SpaceStatus::Active | SpaceStatus::Updating)
    }

    /// The strategy this space declares under `name`, if it declares one: `CreateMemory`'s
    /// `name` doc, "The space must already declare the strategy".
    pub fn declared_strategy(&self, name: &str) -> Option<&MemoryStrategy> {
        self.memory_strategies
            .iter()
            .find(|strategy| strategy.name.as_deref() == Some(name))
    }

    /// Mint the next `memoryId` of this space, with the sequence number that orders it.
    ///
    /// Stays inside `MemoryId`'s modelled `length {min: 1, max: 128}`, in the `mem-` form
    /// the shape's own doc gives as the example.
    pub fn mint_memory_id(&mut self) -> (String, u64) {
        self.next_memory_seq += 1;
        (
            format!("mem-{:012x}", self.next_memory_seq),
            self.next_memory_seq,
        )
    }

    /// Materialise everything the clock has ALREADY made due for this space's memories:
    /// a memory whose expiry has passed is purged, and a memory whose indexing is due
    /// becomes readable. Each was owed at this instant whether or not anybody called.
    pub fn settle_memories(&mut self, now: SystemTime) {
        let now_millis = epoch_millis_of(now);
        // "Searches and lists leave out a memory past its expiry, and reading, updating,
        // or deleting it returns ResourceNotFoundException."
        self.memories
            .retain(|_, memory| memory.expires_at_millis.is_none_or(|at| now_millis < at));
        for memory in self.memories.values_mut() {
            if memory.pending_index.is_some_and(|due| now >= due) {
                memory.pending_index = None;
            }
        }
    }

    /// The memory this space serves under `memory_id`: one it holds that has finished
    /// indexing. Everything else reads as not found.
    pub fn readable_memory(&self, memory_id: &str) -> Option<&StoredMemory> {
        self.memories
            .get(memory_id)
            .filter(|memory| memory.is_indexed())
    }

    /// The memory this space serves under `memory_id` INSIDE the scope a request narrows
    /// to: one this space serves whose actor and strategy are the ones the request asks
    /// for. One operation names the scope, so one place applies it.
    ///
    /// "The ID of the actor / the name of the strategy the memory must belong to. Omit it
    /// to skip this check. If it doesn't match the stored memory, the call fails with
    /// ResourceNotFoundException, as if the memory did not exist."
    pub fn scoped_memory(
        &self,
        memory_id: &str,
        actor_id: Option<&str>,
        strategy_name: Option<&str>,
    ) -> Option<&StoredMemory> {
        self.readable_memory(memory_id).filter(|memory| {
            actor_id.is_none_or(|actor| actor == memory.actor_id)
                && strategy_name.is_none_or(|strategy| strategy == memory.strategy_name)
        })
    }

    /// The `Memory` a read of this record answers.
    ///
    /// `strategyName` is present only while this space still declares the strategy the
    /// memory was written to: the member's own doc says it is "Absent when the memory's
    /// strategy is no longer declared on the space".
    pub fn memory_view(&self, memory: &StoredMemory) -> Memory {
        Memory {
            memory_id: memory.memory_id.clone(),
            memory_type: memory.memory_type.clone(),
            strategy_name: self
                .declared_strategy(&memory.strategy_name)
                .map(|_| memory.strategy_name.clone()),
            content: memory.content.clone(),
            system_metadata: memory.system_metadata(),
            metadata: memory.metadata_map(),
        }
    }

    /// The `MemorySearchSummary` a search result renders for this record: the same
    /// projection a read of the memory answers, plus the relevance score the ranking gave
    /// it.
    ///
    /// `sourceEventIds` is "Absent for a memory created directly with `CreateMemory`",
    /// which is how every memory this store holds came into being, so no result claims an
    /// event it was derived from.
    pub fn memory_search_summary(&self, memory: &StoredMemory, score: f64) -> MemorySearchSummary {
        MemorySearchSummary {
            memory_id: memory.memory_id.clone(),
            memory_type: Some(memory.memory_type.clone()),
            strategy_name: self
                .declared_strategy(&memory.strategy_name)
                .map(|_| memory.strategy_name.clone()),
            content: Some(memory.content.clone()),
            score: Some(score),
            system_metadata: Some(memory.system_metadata()),
            metadata: memory.metadata_map(),
            source_event_ids: None,
        }
    }
}

/// The strategy names a `memoryStrategies` selector list narrows a search or a listing of
/// memories to, or the refusal the list earns. `None` means every strategy of the space:
/// "omitting `memoryStrategies` searches every strategy in the space".
///
/// The rules are the member's own: "Each selector names a memory type and, optionally,
/// specific strategy names of that type. A space can hold several strategies of the same
/// type. A selector without `memoryStrategyNames` searches every strategy of its type ... A
/// name that is not a declared strategy of that type fails with `ValidationException`."
pub fn selected_strategies(
    space: &Space,
    field: &str,
    selectors: Option<&[StrategySelector]>,
) -> Result<Option<BTreeSet<String>>, ValidationException> {
    let Some(selectors) = selectors else {
        return Ok(None);
    };
    let mut selected = BTreeSet::new();
    for selector in selectors {
        match selector.memory_strategy_names.as_deref() {
            Some(names) => {
                for name in names {
                    if space
                        .declared_strategy(name)
                        .is_none_or(|strategy| strategy.r#type != selector.memory_type)
                    {
                        return Err(undeclared_strategy_of_type(
                            field,
                            &space.space_id,
                            name,
                            &selector.memory_type,
                        ));
                    }
                    selected.insert(name.clone());
                }
            }
            // "A selector without memoryStrategyNames searches every strategy of its type."
            None => selected.extend(
                space
                    .memory_strategies
                    .iter()
                    .filter(|strategy| strategy.r#type == selector.memory_type)
                    .filter_map(|strategy| strategy.name.clone()),
            ),
        }
    }
    Ok(Some(selected))
}

/// What a `CreateMemory` `clientToken` names: the memory the first request created, and
/// the parameters it was used with.
#[derive(Debug, Clone)]
pub struct CreateMemoryToken {
    pub space_id: String,
    pub memory_id: String,
    /// The canonical form of the request's parameters
    /// ([`create_memory_fingerprint`]). A retry carrying a different one is a conflict,
    /// not a replay.
    pub fingerprint: String,
    pub recorded_at: SystemTime,
}

/// The canonical text of a `CreateMemory` request's parameters: what an
/// `@idempotencyToken` replay is compared against.
///
/// The members the `clientToken` doc names are exactly the ones that go in: "Reusing the
/// token with a different `name`, `content`, `metadata`, `actorId`, or `sessionId` fails
/// with `ConflictException`", plus the space that owns the memory, because a token
/// presented against another space names no memory of that space. An ABSENT `sessionId`
/// is part of the fingerprint rather than a conflict, because "If you omit `sessionId`, a
/// retry with the same token gets the same session".
pub fn create_memory_fingerprint(
    space_id: &str,
    name: &str,
    content: &str,
    actor_id: &str,
    session_id: Option<&str>,
    metadata: &BTreeMap<String, String>,
) -> String {
    let mut out = String::new();
    push_field(&mut out, "spaceId", space_id);
    push_field(&mut out, "name", name);
    push_field(&mut out, "content", content);
    push_field(&mut out, "actorId", actor_id);
    push_field(&mut out, "sessionId", session_id.unwrap_or("-"));
    for (key, value) in metadata {
        push_field(&mut out, "metadata", &format!("{key}={value}"));
    }
    out
}

/// The sentence a READ of a memory the space does not serve answers with.
///
/// Wholly fixed text: no `spaceId`, `memoryId`, `actorId` or `strategyName` goes into it,
/// because the answer may not say which memory — or whose — was asked for. The members'
/// own docs word an out-of-scope read as failing "as if the memory did not exist", so a
/// caller probing ids must not be able to tell "exists but not yours" from "does not
/// exist" by the wording.
pub const MEMORY_NOT_FOUND_READ_MESSAGE: &str = "No memory with the requested id exists in the space.";

/// The sentence a memory-plane WRITE that resolves no record answers with: the same class
/// of refusal as [`MEMORY_NOT_FOUND_READ_MESSAGE`], in the wording the write side uses,
/// and just as free of anything the request supplied.
///
/// The write side's own sentence opens `No memory record `; the rest of it follows the
/// read sentence word for word, because the two differ only in what they call the thing
/// that did not resolve.
pub const MEMORY_NOT_FOUND_WRITE_MESSAGE: &str =
    "No memory record with the requested id exists in the space.";

/// The refusal a READ of a memory the space serves no record for earns — also the answer
/// when a supplied `actorId` or `strategyName` does not match the stored memory, which the
/// members' own docs word as "as if the memory did not exist", and the answer while a
/// memory is still being indexed. `GetMemory`'s own doc says an expired memory "reads as
/// not found ... the same answer as for an ID that does not exist", so every reason a
/// memory cannot be read answers this one refusal.
pub fn memory_not_found(memory_id: &str) -> ResourceNotFoundException {
    memory_refusal(MEMORY_NOT_FOUND_READ_MESSAGE, memory_id)
}

/// The refusal a memory-plane WRITE that resolves no record earns: every reason the record
/// cannot be reached (never minted, outside the request's actor or strategy, still being
/// indexed, carried past its expiry, already deleted) answers this one sentence.
pub fn memory_record_not_found(memory_id: &str) -> ResourceNotFoundException {
    memory_refusal(MEMORY_NOT_FOUND_WRITE_MESSAGE, memory_id)
}

/// One memory not-found payload: a fixed sentence, plus the modelled identity of the
/// resource that failed to resolve (`resourceId` is "The ID of the resource that wasn't
/// found", which is the member the request's `memoryId` belongs in — never the message).
fn memory_refusal(message: &str, memory_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: message.to_string(),
        resource_id: Some(memory_id.to_string()),
        resource_type: Some(MEMORY_RESOURCE_TYPE.to_string()),
    }
}

/// Refuse a strategy name outside the form the member's own doc states, naming the member
/// it was read from.
///
/// The form is `CreateMemory`'s `name` doc: "The name must be 1 to 64 characters: letters,
/// digits, periods, hyphens, and underscores, starting with a letter or digit."
pub fn check_strategy_name(field: &str, name: &str) -> Result<(), ValidationException> {
    let well_formed = name.len() <= MAX_STRATEGY_NAME_LEN
        && name
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_'));
    if well_formed {
        return Ok(());
    }
    Err(invalid_field(
        field,
        format!(
            "Strategy name {name} isn't valid. A name is 1 to {MAX_STRATEGY_NAME_LEN} \
             characters: letters, digits, periods, hyphens, and underscores, starting with \
             a letter or digit."
        ),
        "fieldValidationFailed",
    ))
}

/// The refusal a strategy name the space does not declare earns.
///
/// One wording wherever an operation names a strategy of a space, because the request is
/// wrong in exactly one way: the space declares no strategy under that name. The
/// `memoryStrategies` doc states the answer — "A name that is not a declared strategy of
/// that type fails with `ValidationException`" — and `CreateMemory`'s `name` doc states
/// the requirement, "The space must already declare the strategy".
pub fn undeclared_strategy(field: &str, space_id: &str, name: &str) -> ValidationException {
    invalid_field(
        field,
        format!("Space {space_id} doesn't declare a memory strategy named {name}."),
        "fieldValidationFailed",
    )
}

/// The refusal a strategy name a SELECTOR names earns when the space declares no strategy
/// of that type under it — whether it declares none at all or declares one of another type.
///
/// A selector always names the type together with the names, and the `memoryStrategies` doc
/// states the answer for exactly that pair: "A name that is not a declared strategy of that
/// type fails with `ValidationException`."
pub fn undeclared_strategy_of_type(
    field: &str,
    space_id: &str,
    name: &str,
    memory_type: &str,
) -> ValidationException {
    invalid_field(
        field,
        format!("Space {space_id} doesn't declare a {memory_type} memory strategy named {name}."),
        "fieldValidationFailed",
    )
}

/// The most metadata entries one memory holds: `MetadataMap`'s modelled
/// `length {min: 0, max: 15}`.
///
/// A request's own map is held to it before a handler runs. The bound is re-applied to the
/// RESULT of an update, because `UpdateMemory`'s `metadata` doc says "Limits apply to the
/// resulting metadata, not to the request" — a `MERGE` of two entries into fourteen stored
/// ones is a request inside the bound whose result is not.
pub const MAX_METADATA_ENTRIES: usize = 15;

/// The metadata an update leaves on the memory: what `metadata` and `metadataMode` ask for,
/// applied to what the record stores.
///
/// Three rules, all the members' own docs. `metadata` omitted leaves the stored map alone
/// ("Omitted fields keep their stored values"). `REPLACE`, the default, "Replace[s] the
/// stored metadata with exactly the entries supplied, removing any key not present".
/// `MERGE` "Merges the supplied entries into the stored metadata. Keys that you don't
/// supply keep their values. An entry whose value is the empty string removes that key."
/// The result is held to [`MAX_METADATA_ENTRIES`], "not to the request".
pub fn updated_metadata(
    stored: &BTreeMap<String, String>,
    requested: Option<BTreeMap<String, String>>,
    merge: bool,
) -> Result<BTreeMap<String, String>, ValidationException> {
    let Some(requested) = requested else {
        return Ok(stored.clone());
    };
    let resolved = if merge {
        let mut resolved = stored.clone();
        for (key, value) in requested {
            if value.is_empty() {
                resolved.remove(&key);
            } else {
                resolved.insert(key, value);
            }
        }
        resolved
    } else {
        requested
    };
    if resolved.len() > MAX_METADATA_ENTRIES {
        return Err(invalid_field(
            "metadata",
            format!(
                "The resulting metadata would hold {} entries. A memory holds at most \
                 {MAX_METADATA_ENTRIES}.",
                resolved.len()
            ),
            "fieldValidationFailed",
        ));
    }
    Ok(resolved)
}

/// When a memory written at `created_at_millis` expires in a space that keeps each memory
/// for `memory_expiry_days`.
///
/// The member's own doc: "How many days the space keeps each memory, from 0 to 3650,
/// counted from when the service writes the memory. 0 means memories never expire. If you
/// omit it, memories never expire."
pub fn memory_expiry_millis(memory_expiry_days: Option<i32>, created_at_millis: i64) -> Option<i64> {
    memory_expiry_days
        .filter(|&days| days > 0)
        .map(|days| created_at_millis.saturating_add(i64::from(days).saturating_mul(MILLIS_PER_DAY)))
}
