// SPDX-License-Identifier: CC0-1.0

//! The single integration-test target of this crate.
//!
//! Every `tests/all/<name>.rs` beside this file is one suite of this target, declared by
//! the line below — so a new suite is a new file there and nothing else. A suite left at
//! the top level of `tests/` would be a cargo target of its own, which the crate's layout
//! check refuses.
automod::dir!("tests/all");
