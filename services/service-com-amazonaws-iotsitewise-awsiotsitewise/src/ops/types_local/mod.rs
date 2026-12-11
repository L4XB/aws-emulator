// SPDX-License-Identifier: CC0-1.0

//! The declaration of this service's HAND-AUTHORED type modules.
//!
//! WHY THIS MODULE EXISTS. One of this service's type modules is written by hand:
//! `types/invoke_assistant_types.rs`, because the op-stub generator declines an operation
//! whose output carries a `@streaming` event-stream member (`../SKIPPED_STUBS.md` records
//! it), so neither `InvokeAssistant`'s shapes nor its handler were ever emitted.
//!
//! What cannot live in `types/mod.rs` is its DECLARATION. That file carries `@generated`:
//! a model update rewrites it from the model and lists exactly the modules the generator
//! rendered, so a refresh drops every hand-authored module from it and the crate stops
//! building — which is what the update this module was added for did. The `mod` line lives
//! here instead, in a module the generator does not write, declared from `src/service.rs`:
//! the one file this crate's scaffold emits once and never regenerates.
//!
//! The module keeps its file where it is (a file at a generated path without the
//! `@generated` marker is hand-written, and an update neither overwrites nor deletes one),
//! so the `#[path]` below points back into `types/`. Every shape is declared exactly once
//! across this module and the rendered ones — a shape the model now declares for another
//! operation is reached from `crate::ops::types` rather than re-declared here — and the
//! module is re-exported, so one `use crate::service::types_local::*;` in the handler
//! resolves the shapes of its operation that the model's own rendering does not carry.

/// The declared half of `InvokeAssistant`'s request and response, and the events its
/// response stream carries.
#[path = "../types/invoke_assistant_types.rs"]
pub mod invoke_assistant_types;

#[allow(unused_imports)]
pub use invoke_assistant_types::*;
