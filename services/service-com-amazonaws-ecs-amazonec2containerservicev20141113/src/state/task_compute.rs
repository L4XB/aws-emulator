// SPDX-License-Identifier: CC0-1.0

//! The COMPUTE one task is allocated, as every task read reports it.
//!
//! Amazon ECS answers a `taskComputeId` on each task it places and on each task it describes
//! — recorded behaviour: the published model snapshot declares no such member, so the
//! declaration lives in this crate's overlay (`smithy-model/LOCAL-ADDITIONS.md`). It names
//! the compute allocation the task runs on, which is what a client keys a launched task to
//! its allocation by.
//!
//! One task is placed on one allocation, so the id is the task's OWN allocation and is
//! derived from the task's identity ([`task_compute_id`]): every read of one task reports the
//! same id, no two tasks share one, and it is not the task id — the allocation is not the
//! task, so a client cannot read one out of the other.

use ::sha2::{Digest, Sha256};

/// How many hexadecimal digits the id carries: the 32 Amazon ECS spells the identifiers it
/// mints in, the length of a task id
/// ([`super::ComAmazonawsEcsAmazonec2containerservicev20141113State::next_task_id`]) and of a
/// container-instance id.
const TASK_COMPUTE_ID_DIGITS: usize = 32;

/// The id of the compute `task_id`'s task is allocated.
///
/// A digest of the task's own id, cut to the digit count above: a FUNCTION of the task, so it
/// is stable across every read of that task without anything being stored for it, distinct
/// for distinct tasks, and distinct from the task id itself.
pub fn task_compute_id(task_id: &str) -> String {
    let digest = Sha256::digest(task_id.as_bytes());
    let mut id = ::hex::encode(digest);
    id.truncate(TASK_COMPUTE_ID_DIGITS);
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the id is a function of the task — the same task reads back the same id, two
    /// tasks read back different ones, and it is never the task's own id — whatever the task
    /// id's shape.
    #[test]
    fn the_compute_id_is_a_stable_distinct_function_of_the_task_id() {
        // The rows differ along the SHAPE of the task id: the 32 hexadecimal digits this
        // store mints, one that is all zeroes, a long one and a short one.
        let rows = [
            ("a minted id", "00000000000000000000000000000001"),
            ("another minted id", "00000000000000000000000000000002"),
            ("all zeroes", "00000000000000000000000000000000"),
            ("a short id", "a1"),
            ("a long id", &"f".repeat(64)[..]),
        ];
        let mut seen: Vec<String> = Vec::new();
        for (case, task_id) in rows {
            let id = task_compute_id(task_id);
            assert_eq!(
                id.len(),
                TASK_COMPUTE_ID_DIGITS,
                "case {case:?}: expected {TASK_COMPUTE_ID_DIGITS} digits, got {id:?}"
            );
            assert!(
                id.bytes().all(|digit| digit.is_ascii_hexdigit()),
                "case {case:?}: expected hexadecimal digits, got {id:?}"
            );
            assert_eq!(
                id,
                task_compute_id(task_id),
                "case {case:?}: expected the same task to read back the same id, got {id:?}"
            );
            assert_ne!(
                id, task_id,
                "case {case:?}: the compute allocation is not the task, got {id:?}"
            );
            assert!(
                !seen.contains(&id),
                "case {case:?}: expected an id no other task carries, got {id:?} among \
                 {seen:?}"
            );
            seen.push(id);
        }
    }
}
