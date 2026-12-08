// SPDX-License-Identifier: CC0-1.0

//! The reading a guest's memory bound is judged against beside the faulted pages of its own
//! thread: what this PROCESS is holding right now, as its own allocator counts it.
//!
//! The rule under test: a count of faulted pages only ever RISES, so it says how much memory a
//! thread has TOUCHED and not how much it is holding — a page given back and touched again is
//! counted twice. What the allocator is holding is the other side of that: it rises with every
//! allocation this process takes and falls with every one it gives back, so a guest's bound can be
//! judged on both and a guest that has released what it allocated is not read as still holding it.
//!
//! Driven through this crate's own public reading, on memory this test really holds, so what is
//! pinned is the reading a service's bounds take rather than an arithmetic of its own.

use python_guest_substrate::{faulted_bytes, process_held_bytes};

/// One mebibyte.
const MEBIBYTE: usize = 1024 * 1024;

/// How much memory a row holds to be seen holding it. Far above the noise of a test process and
/// far below what the host running this suite has.
const HELD_MEBIBYTES: usize = 64;

/// How much of that the reading has to show, which is less than the whole: the rest of this
/// process goes on allocating and releasing beside the row, so each assertion is on a movement no
/// other activity of this process could account for rather than on an exact figure.
const SEEN_MEBIBYTES: usize = 32;

/// RULE: the reading RISES with memory this process is holding, so a bound judged on it is judged
/// on what is held.
#[test]
fn the_held_reading_rises_with_the_memory_this_process_holds() {
    let before = process_held_bytes();
    let held = vec![0u8; HELD_MEBIBYTES * MEBIBYTE];
    let holding = process_held_bytes();
    assert!(
        holding >= before + (SEEN_MEBIBYTES * MEBIBYTE) as u64,
        "holding {HELD_MEBIBYTES} MiB: expected the held reading to rise by at least \
         {SEEN_MEBIBYTES} MiB over {before}, got {holding}"
    );
    // The thread's own fault count is the reading this one bounds: both say this thread took the
    // memory, and only this one can say it gave it back.
    assert!(
        faulted_bytes() > 0,
        "holding {HELD_MEBIBYTES} MiB: expected this thread's faulted pages to be reported, got 0"
    );
    assert_eq!(
        held.len(),
        HELD_MEBIBYTES * MEBIBYTE,
        "the row must still be holding its own block when the reading is taken"
    );
}

/// RULE (the other half): the reading FALLS with memory this process has given back, which is
/// what a fault count cannot say.
#[test]
fn the_held_reading_falls_with_the_memory_this_process_gives_back() {
    let before = process_held_bytes();
    let held = vec![0u8; HELD_MEBIBYTES * MEBIBYTE];
    let holding = process_held_bytes();
    assert!(
        holding >= before + (SEEN_MEBIBYTES * MEBIBYTE) as u64,
        "holding {HELD_MEBIBYTES} MiB: expected the held reading to rise by at least \
         {SEEN_MEBIBYTES} MiB over {before}, got {holding}"
    );
    drop(held);
    let given_back = process_held_bytes();
    assert!(
        given_back + (SEEN_MEBIBYTES * MEBIBYTE) as u64 <= holding,
        "after giving {HELD_MEBIBYTES} MiB back: expected the held reading to fall by at least \
         {SEEN_MEBIBYTES} MiB under {holding}, got {given_back}"
    );
}
