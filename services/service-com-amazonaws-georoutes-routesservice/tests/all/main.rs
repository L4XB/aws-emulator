// SPDX-License-Identifier: CC0-1.0

//! Single integration-test target for this crate.
//!
//! Put a new suite at `tests/all/<name>.rs`: `automod` declares one module per file in
//! this directory, so there is nothing to add here. To group suites, add
//! `tests/all/<group>.rs` holding `automod::dir!("tests/all/<group>");`.
automod::dir!("tests/all");
