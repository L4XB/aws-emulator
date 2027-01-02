// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — an EMPTY suite, the husk of a second driving, over the whole assembled router, of
//! rules the OWNING crates pin in their own test targets, kept because `automod` declares one
//! module per `.rs` file beside it and the tool set that emptied this one can write a file but not
//! remove it.
//!
//! What it held: a stack-declared stage's `accessLogSettings` delivering one record per answered
//! request into the log group the declaration named.
//!
//! Who holds those rules now: API Gateway's own crate drives the destination, the record it renders
//! and the one-record-per-request delivery over the services it mounts itself, and CloudWatch Logs'
//! own crate drives what a group's readers report of the events it took — exactly as the husks of
//! this family beside it record for the same rules driven without a stack.
//!
//! Why it is empty rather than absent: the `core/router/tests/all` binary links every service
//! crate and every router suite, and it stands at the size ceiling the x86-64 release links
//! under — a binary that does not link blocks every release, and the merge gate refuses every fix
//! while it is over. A second driving, through the heaviest harness in this target, of rules the
//! owning crate already pins is the coverage that costs that binary the most and buys the least.
//! The next change able to delete a path should delete this one.
