// SPDX-License-Identifier: CC0-1.0

//! The declaration of this service's HAND-WRITTEN type module.
//!
//! WHY THIS MODULE EXISTS. `types/procurement_portal_value_set.rs` declares the one
//! request that names a procurement portal from the overlay model beside the snapshot,
//! so its portal member admits every portal this service serves (the module's own docs
//! say why). What cannot live in `types/mod.rs` is the FILE: that file carries
//! `@generated`, so a model update rewrites it with exactly the modules the generator
//! rendered. What it does carry is the one `mod` line that loads THIS module
//! (`#[path = "../types_local/mod.rs"] mod local;`, re-exported there like every
//! generated module), which the generator emits for the hand-written types of any
//! service — so a hand-written module needs only its own `mod` line here, in a file the
//! generator does not write.
//!
//! The module keeps its file where it is (a file at a generated path without the
//! `@generated` marker is hand-written, and an update neither overwrites nor deletes
//! one), so the `#[path]` below points back into `types/`. It is re-exported here and
//! again by `types/mod.rs`, so a handler reaches it as `crate::ops::types::<name>`,
//! exactly as it reaches a rendered type.

/// The create request as the request boundary reads it.
#[path = "../types/procurement_portal_value_set.rs"]
pub mod procurement_portal_value_set;

#[allow(unused_imports)]
pub use procurement_portal_value_set::*;
