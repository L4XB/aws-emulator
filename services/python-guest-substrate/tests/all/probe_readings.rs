// SPDX-License-Identifier: CC0-1.0

//! What the two readings a guest's memory bound is judged on say about a thread that MOVES
//! memory through a buffer and gives each block back.
//!
//! The rule under test: a count of faulted pages says how much memory a thread has TOUCHED, and
//! only ever rises, so a thread that streams a payload through a buffer it releases each time has
//! touched the whole stream; what this process is HOLDING does not rise with it, because the
//! memory went back. A bound on what a guest holds is therefore judged on both readings
//! ([`process_held_bytes`] beside [`faulted_bytes`]) and never on the fault count alone, which
//! would charge such a thread the whole stream.
//!
//! Driven on memory this test really moves, through this crate's own public readings: the suite
//! PROBES those readings rather than any arithmetic over them.

use python_guest_substrate::{faulted_bytes, process_held_bytes};

/// One mebibyte.
const MEBIBYTE: usize = 1024 * 1024;

/// The block this suite moves, and how many of them: their product is the stream it has moved,
/// far more than the two blocks it holds at any instant.
const BLOCK_MEBIBYTES: usize = 16;
/// See [`BLOCK_MEBIBYTES`].
const BLOCKS: usize = 64;

/// How much of that stream the held reading may show as growth for the assertion to hold: a
/// quarter of what was moved, which is still many times the two blocks really held. Generous
/// against the rest of this process allocating beside the row — what the row is about is that the
/// reading does not follow the stream.
const SHOWN_AT_MOST_MEBIBYTES: usize = (BLOCK_MEBIBYTES * BLOCKS) / 4;

/// RULE: a thread that gives each block back is not reported as holding the stream it moved —
/// the held reading stays far below it, however far the fault count has risen.
#[test]
fn a_thread_that_gives_its_memory_back_is_not_reported_as_holding_it() {
    let faulted_before = faulted_bytes();
    let mut lowest = process_held_bytes();
    let mut highest = lowest;
    // A RING of two blocks: the block of the round before is still held when the next one is
    // taken, which is how a handler that streams through a buffer holds its memory — and what
    // defeats an allocator's reuse of the one region.
    let mut ring: [Vec<u8>; 2] = [Vec::new(), Vec::new()];
    for round in 0..BLOCKS {
        let mut block = vec![0u8; BLOCK_MEBIBYTES * MEBIBYTE];
        // Written, not merely reserved: pages nothing touched are not memory the kernel made
        // resident, so every round really takes its block.
        for page in block.chunks_mut(4096) {
            page[0] = 1;
        }
        ring[round % 2] = block;
        let held = process_held_bytes();
        lowest = lowest.min(held);
        highest = highest.max(held);
    }
    let moved = BLOCK_MEBIBYTES * BLOCKS;
    let holding = (ring[0].len() + ring[1].len()) / MEBIBYTE;
    let shown = (highest.saturating_sub(lowest) as usize) / MEBIBYTE;
    assert!(
        shown <= SHOWN_AT_MOST_MEBIBYTES,
        "moving {moved} MiB through two blocks ({holding} MiB held at the end): expected the held \
         reading to grow by at most {SHOWN_AT_MOST_MEBIBYTES} MiB, got {shown} MiB"
    );
    assert!(
        faulted_bytes() > faulted_before,
        "moving {moved} MiB: expected this thread's faulted pages to have risen over \
         {faulted_before}, got {}",
        faulted_bytes()
    );
}
