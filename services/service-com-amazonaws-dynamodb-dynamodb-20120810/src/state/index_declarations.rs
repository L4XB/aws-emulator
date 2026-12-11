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
//! surface declaring a table's indexes states the same way: more indexes of one kind than
//! a table may carry, named by that KIND rather than by the member that carried them
//! ([`index_count_exceeds_limit_message`]), and a key schema that does not begin with the
//! table's own partition key ([`index_leading_hash_key_message`]).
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

/// AWS's text for a request declaring more indexes of one kind than a table may carry.
///
/// Fixed but for the KIND of index whose count was broken and the limit that kind has: the
/// defect is the COUNT, so the sentence states neither how many the request sent nor which
/// index was the one too many — a caller learns which quota it broke and what the quota is.
/// `index` is the kind of index in the SINGULAR, as the model names the element shape of
/// the list that carried the declarations (`GlobalSecondaryIndex`, `LocalSecondaryIndex`,
/// `VectorIndex`): the limit is on the indexes a table carries rather than on the length of
/// one request member, so every member a kind of index is declared in — a create's own list
/// and a restore's override of it — states the quota in those same words.
pub fn index_count_exceeds_limit_message(index: &str, limit: usize) -> String {
    format!("{INVALID_PARAMETER_CLAUSE}: {index} count exceeds the per-table limit of {limit}")
}

/// Refuse a declaration of `count` indexes of the kind `index` names when a table carries
/// at most `limit` of them — and admit every count up to it.
pub fn check_index_count(index: &str, count: usize, limit: usize) -> Result<(), RequestError> {
    if count > limit {
        return Err(RequestError::Validation(index_count_exceeds_limit_message(
            index, limit,
        )));
    }
    Ok(())
}

/// The kinds of secondary index a table carries, as the model names the element shape of
/// each list they are declared in — which is how the sentence above names the quota.
pub const GLOBAL_SECONDARY_INDEX: &str = "GlobalSecondaryIndex";
pub const LOCAL_SECONDARY_INDEX: &str = "LocalSecondaryIndex";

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
