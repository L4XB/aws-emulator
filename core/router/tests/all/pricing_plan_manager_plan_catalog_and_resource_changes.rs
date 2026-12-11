// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test any more, and nothing in it compiles into one.
//!
//! The Pricing Plan Manager suite it held needs ONE service, so it now lives in that
//! service's own crate, at
//! `services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/tests/all/plan_catalog_and_resource_changes.rs`,
//! where that crate's `tests/all/main.rs` picks it up with no declaration. Nothing was
//! dropped in the move — every rule, row and read-back went with it, and the one HTTP
//! harness it borrowed from a sibling suite here is a request builder of its own there — and
//! this target, which links every service crate, no longer carries a single-service suite.
//!
//! The file stays because `automod` declares one module per file of this directory and this
//! fixer's tool set can write a file but not remove one; the next change to touch this
//! directory should delete it.
