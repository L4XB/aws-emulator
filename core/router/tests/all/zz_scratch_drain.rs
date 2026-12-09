// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a scratch reconstruction, kept only because it cannot be
//! deleted.
//!
//! It reconstructed, on the assembled router, what draining a container instance does to the
//! service task it was running. The scheduler rules it was opened for are stated and read back
//! by the Amazon ECS suites of this directory that own them, which stay.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. The
//! scratch reconstructions of this directory are where that reach was bought most cheaply.
//! `automod` compiles every file beside it, so this one is still declared; it asserts nothing,
//! on purpose.
