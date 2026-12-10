// SPDX-License-Identifier: CC0-1.0

//! The declaration of this service's HAND-WRITTEN type module.
//!
//! WHY THIS MODULE EXISTS. [`exception_shapes`] declares the error shapes the model
//! binds to the SERVICE rather than to any one operation (its own docs say why the
//! generator renders none of them). What cannot live in `types/mod.rs` is its
//! DECLARATION: that file carries `@generated`, so a model update rewrites it listing
//! exactly the modules the generator rendered and drops every hand-written module's
//! `mod` line from it. The `mod` line lives here instead, in a module the generator
//! does not write, declared from `src/service.rs` — one of the files this crate's
//! scaffold emits once and never regenerates.
//!
//! Everything declared here is re-exported, so `use crate::service::types_local::*;`
//! in a handler resolves what the model's own rendering does not carry.

/// The error shapes every operation of this service inherits from the service shape.
pub mod exception_shapes;

#[allow(unused_imports)]
pub use exception_shapes::*;
