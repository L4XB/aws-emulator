// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty.
//!
//! The rule this file was opened to trace — that a build whose claimed run is never recorded is
//! still owed that run, and still reaches an outcome — is pinned by `claimed_run_is_a_lease.rs`,
//! which drives it over the whole table of claims a build can carry rather than the one
//! arrangement traced here. The file is left without items because this crate's integration tests
//! are one target and `automod` declares one module per `.rs` file under `tests/all/`.
