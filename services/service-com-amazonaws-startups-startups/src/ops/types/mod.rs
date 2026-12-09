// SPDX-License-Identifier: CC0-1.0

//! Type definitions for this service's operation.
//!
//! HAND-AUTHORED: the scaffold's op-stub generator declined this service's one
//! operation (`../SKIPPED_STUBS.md`), so it emitted no `types/` module either.
//! The layout is the generated one all the same — each structure, union and
//! error shape is declared exactly once in an `<operation>_types` module, and
//! every submodule is re-exported here, so `use super::types::*` resolves a
//! type wherever it lives.

pub mod get_spend_summary_types;

#[allow(ambiguous_glob_reexports, unused_imports)]
pub use get_spend_summary_types::*;
