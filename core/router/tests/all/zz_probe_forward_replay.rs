// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept only because it cannot be deleted.
//!
//! It drove EventBridge's two second-hand publications (a bus-to-bus forward and an archive
//! replay) against the whole assembled router, as a probe into what the router answers for
//! them. Both rules are stated and read back by the suites beside it that own them, so what
//! this file held was a second driving of the same behaviour through the heaviest harness in
//! this target.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. The
//! probes of this directory are where that reach was bought most cheaply. `automod` compiles
//! every file beside it, so this one is still declared; it asserts nothing, on purpose, and the
//! fixer tool set that wrote it can write a file but not remove one.
