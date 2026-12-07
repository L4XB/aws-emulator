// SPDX-License-Identifier: CC0-1.0

//! This service's HAND-AUTHORED type module, as the rendered `types/mod.rs` reaches it.
//!
//! WHY THE MODULE EXISTS. The members a SageMaker READ answers with that the on-disk model
//! does not declare cannot be rendered by the scaffold generator at all — a Rust field with
//! no member behind it is a compile error for `#[smithy_macros::smithy(shape = ...)]` — so
//! they are written by hand, in `src/ops/types/recorded_read_members.rs`, beside the
//! rendered files (a file at a generated path without the `@generated` marker is
//! hand-written, and an update neither overwrites nor deletes one).
//!
//! WHY THIS FILE ONLY RE-EXPORTS. The hand-authored file's `mod` line cannot live in
//! `types/mod.rs`: that file carries `@generated`, so a model update rewrites it from the
//! model and drops every hand-authored declaration from it. It cannot live here either: the
//! rendered `types/mod.rs` declares THIS file as a module of its own, so a `mod` line here
//! would compile the hand-authored file twice — once under `crate::ops::types` and once
//! under the module root that declares this one — and one structure would exist as two
//! unrelated types of the same name. The single `mod` line therefore lives in `src/state.rs`
//! (`crate::state::recorded_read_members`), a module root the scaffold emits once and never
//! regenerates, and this file re-exports it.
//!
//! Every shape is declared exactly once across this module and the rendered ones, and
//! everything is re-exported here, so `use crate::state::types_local::*;` beside
//! `use super::types::*;` resolves every shape of an operation to the SAME type.

#[allow(unused_imports)]
pub use crate::state::types_local::*;
