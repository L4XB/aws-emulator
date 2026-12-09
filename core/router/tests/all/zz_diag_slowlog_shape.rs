// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a diagnostic, kept only because it cannot be deleted.
//!
//! It drove the slow-log and application-log publishing a client turns on with
//! `UpdateDomainConfig` end to end over real sockets, as a diagnostic into the shape of the
//! records such a reader sees. The log-publishing rules it was opened for are stated and read
//! back by the OpenSearch suites that own them, which stay.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! started-emulator diagnostic is the most expensive shape of suite in this directory, so it is
//! where that reach was bought most cheaply. `automod` compiles every file beside it, so this
//! one is still declared; it asserts nothing, on purpose.
