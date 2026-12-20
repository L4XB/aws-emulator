// SPDX-License-Identifier: CC0-1.0

//! How a request's INDEX DECLARATIONS are refused.
//!
//! Two facts about the declaration a request carries rather than about what the store
//! holds, so they live here and not in the operations that read them:
//!
//! * a name declared for two indexes of one table. "The name must be unique among all
//!   other indexes on this table" (`GlobalSecondaryIndex$IndexName`, and
//!   `LocalSecondaryIndex$IndexName` word for word), so a declaration that states the
//!   same name twice names no two indexes and is refused — with a sentence about the
//!   repeated NAME and nothing about which member or which index family it arrived in,
//!   because the fact is the same in all of them ([`duplicate_index_name_message`]);
//! * an entry of an index-update list that asks for no action at all. Each entry of such
//!   a list "represents one of the following" (the `GlobalSecondaryIndexUpdate` doc) — one
//!   action per entry — so an entry carrying none of its action members describes no
//!   change, and the refusal names the member paths one of them has to arrive in
//!   ([`no_index_action_message`], [`one_index_action_message`]).
//!
//! Beside them, the two facts about an index COUNT and an index's leading key that every
//! surface declaring a table's indexes states the same way: more indexes of one KIND than a
//! table may carry, in the sentence AWS words for that kind of index
//! ([`IndexKind::count_exceeds_limit_message`]), and a key schema that does not begin with
//! the table's own partition key ([`index_leading_hash_key_message`]).
//!
//! Both sentences open with the clause every refusal of a parameter value in this service
//! carries ([`super::INVALID_PARAMETER_CLAUSE`]). `super` re-exports this module, so every
//! caller still names them `crate::state::…`.

use super::{RequestError, INVALID_PARAMETER_CLAUSE};

/// AWS's text for a request that declares one index name twice.
///
/// Fixed throughout but for the repeated name: the defect is that the DECLARATION names
/// two indexes the same, which is the same defect whichever index lists the two entries
/// arrived in — two global secondary indexes, two local ones, a vector index and a
/// secondary one, or two entries of one update list — so every surface that declares an
/// index draws this one sentence rather than naming its own member.
pub fn duplicate_index_name_message(name: &str) -> String {
    format!("{INVALID_PARAMETER_CLAUSE}: Duplicate index name: {name}")
}

/// Refuse a declaration that states `name` for a second index.
pub fn duplicate_index_name(name: &str) -> RequestError {
    RequestError::Validation(duplicate_index_name_message(name))
}

/// The kinds of index a table carries, each of which states its per-table quota in the
/// sentence AWS words for THAT kind: the quota is enforced the same way for all of them,
/// but the refusal is not one shared sentence, so a kind never borrows another's wording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexKind {
    /// `CreateTable$GlobalSecondaryIndexes`, and the `GlobalSecondaryIndexOverride` of a
    /// restore.
    GlobalSecondary,
    /// `CreateTable$LocalSecondaryIndexes`, and the `LocalSecondaryIndexOverride` of a
    /// restore.
    LocalSecondary,
    /// `CreateTable$VectorIndexes`, and the `Create` action of `UpdateTable$VectorIndexUpdates`.
    Vector,
}

impl IndexKind {
    /// AWS's text for a request declaring more indexes of this kind than a table may carry.
    ///
    /// Fixed but for the limit in force: the defect is the COUNT, so the sentence states
    /// neither how many the request sent nor which index was the one too many — a caller
    /// learns which quota it broke and what the quota is. The limit is on the indexes a
    /// table CARRIES rather than on the length of one request member, so every member one
    /// kind of index is declared in — a create's own list, a restore's override of it, an
    /// index added later — states that kind's quota in these same words.
    ///
    /// The subject is the one AWS words for each kind: the local secondary quota counts
    /// the indexes (`Number of LocalSecondaryIndexes exceeds per-table limit of <n>`), and
    /// the global secondary and vector quotas state the kind's own count (`<Kind> count
    /// exceeds the per-table limit of <n>`).
    #[must_use]
    pub fn count_exceeds_limit_message(self, limit: usize) -> String {
        match self {
            Self::LocalSecondary => format!(
                "{INVALID_PARAMETER_CLAUSE}: Number of LocalSecondaryIndexes exceeds per-table \
                 limit of {limit}"
            ),
            Self::GlobalSecondary => format!(
                "{INVALID_PARAMETER_CLAUSE}: GlobalSecondaryIndex count exceeds the per-table \
                 limit of {limit}"
            ),
            Self::Vector => format!(
                "{INVALID_PARAMETER_CLAUSE}: VectorIndex count exceeds the per-table limit of \
                 {limit}"
            ),
        }
    }
}

/// Refuse a declaration of `count` indexes of the kind `kind` when a table carries at most
/// `limit` of them — and admit every count up to it.
pub fn check_index_count(
    kind: IndexKind,
    count: usize,
    limit: usize,
) -> Result<(), RequestError> {
    if count > limit {
        return Err(RequestError::Validation(
            kind.count_exceeds_limit_message(limit),
        ));
    }
    Ok(())
}

/// AWS's text for an index whose key schema does not LEAD with the table's own partition
/// key, which a local secondary index's must: "the key schema must begin with the same
/// partition key as the table" (`CreateTable$LocalSecondaryIndexes`).
///
/// The sentence names the index the request declared and both attribute names — the one the
/// index led with and the one the table's key schema leads with — each read off the
/// request, so a caller sees which of the two schemas it has to change.
pub fn index_leading_hash_key_message(
    index_name: &str,
    index_hash_key: &str,
    table_hash_key: &str,
) -> String {
    format!(
        "{INVALID_PARAMETER_CLAUSE}: Index KeySchema does not have the same leading hash key as \
         table KeySchema for index: {index_name}. index hash key: {index_hash_key}, table hash \
         key: {table_hash_key}"
    )
}

/// AWS's text for a RESTORE whose index override names an index the source it restores from
/// never carried.
///
/// "The indexes provided should match existing secondary indexes. You can choose to exclude
/// some or all of the indexes at the time of restore"
/// (`RestoreTableFromBackup$GlobalSecondaryIndexOverride`, and
/// `RestoreTableToPointInTime$GlobalSecondaryIndexOverride` word for word): the override
/// SELECTS from what the source had, so an entry naming anything else asks for an index to be
/// created by the restore, which a restore does not do. The sentence states exactly that, with
/// the index name read off the request and the rest fixed text — one sentence for both restore
/// surfaces, because the rule and the member are the same whichever source the restore reads.
pub fn index_override_absent_from_source_message(index_name: &str) -> String {
    format!(
        "Invalid Request: Index {index_name} does not match a secondary index that existed in \
         the source table and cannot be created during the restore operation"
    )
}

/// Refuse such an override entry.
pub fn index_override_absent_from_source(index_name: &str) -> RequestError {
    RequestError::Validation(index_override_absent_from_source_message(index_name))
}

/// Every action member of one index-update structure, as `<Shape>.<Member>`, in the order
/// the model declares them — which is the order the sentences below name them in.
fn action_paths(shape: &str, actions: &[&str]) -> String {
    actions
        .iter()
        .map(|action| format!("{shape}.{action}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// AWS's text for an entry of an index-update list that carries NONE of its action
/// members: the entry asks for no change, and the sentence names each member path one of
/// them has to arrive in.
pub fn no_index_action_message(shape: &str, actions: &[&str]) -> String {
    format!(
        "{INVALID_PARAMETER_CLAUSE}: One of {} must not be null",
        action_paths(shape, actions)
    )
}

/// The other half of the same rule, for an entry that carries MORE than one of them: one
/// entry is one action ("Represents one of the following" — the `GlobalSecondaryIndexUpdate`
/// doc), so an entry stating two describes no single change the table could apply. The
/// member paths are named exactly as the sentence above names them, since it is the same
/// rule about the same members.
pub fn one_index_action_message(shape: &str, actions: &[&str]) -> String {
    format!(
        "{INVALID_PARAMETER_CLAUSE}: Only one of {} may be specified",
        action_paths(shape, actions)
    )
}
