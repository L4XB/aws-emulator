// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept only because it cannot be deleted.
//!
//! It probed what a Step Functions execution's status change publishes on the assembled
//! router. The delivery rules it was opened for are stated and read back by the suites of this
//! directory that own them — the scoped-grant one on a started emulator among them — which
//! stay.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. The
//! probes of this directory are where that reach was bought most cheaply. `automod` compiles
//! every file beside it, so this one is still declared; it asserts nothing, on purpose.
