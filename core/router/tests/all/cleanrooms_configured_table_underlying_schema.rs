// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED, kept because `automod` declares one module
//! per `.rs` file under `tests/all/` and nothing in this checkout can remove a file.
//!
//! It drove how a Clean Rooms configured table's `allowedColumns` are judged against the DATA
//! CATALOG table its `glue` reference names, and how a relation of that table reports the type
//! the catalog declares for each of its columns. Both calls it made were Clean Rooms' and
//! Glue's, and the crate that owns the first DEPENDS on the one that owns the second, so the
//! rows now live in that crate — row for row, assertion for assertion, against a router
//! carrying the same two services:
//! `services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/state/underlying_tables.rs`
//! (the allowed-column rule) and `.../src/state/schemas.rs` (the column types a relation
//! reports, and the readiness its analysis rule type carries).
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! suite whose services ONE crate already carries is code this binary pays for and nothing in
//! it needs, so it is where that reach is bought most cheaply. It asserts nothing, on purpose.
