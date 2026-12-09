// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a profile run, kept only because it cannot be deleted.
//!
//! It drove a bulk fan-out on the assembled router to profile which events each subscriber
//! sees. The partition it was opened for is stated and read back by
//! `events_custom_bus_fan_out_drained_by_long_polling_subscribers.rs` and
//! `events_bulk_fan_out_onto_a_holding_queue.rs`, whose own headers name this file as the
//! profile beside them; both stay.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! bulk profile run is the most expensive shape of suite in this directory, so it is where
//! that reach was bought most cheaply. `automod` compiles every file beside it, so this one is
//! still declared; it asserts nothing, on purpose.
