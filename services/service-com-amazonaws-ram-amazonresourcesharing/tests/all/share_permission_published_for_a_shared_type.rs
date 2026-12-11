// SPDX-License-Identifier: CC0-1.0

//! Superseded — this file is intentionally empty. It carries no test; it stays beside the
//! other suites only because this fixer's tool set can write a file but not remove one, and
//! an empty module compiles to nothing. The next change to touch this directory should
//! delete it.
//!
//! The suite it carried — a managed permission this service publishes for a resource type
//! it shares is reported by the share-scoped read of every share that permission governs —
//! was moved out of `core/router/tests/all/` into this crate twice over, under two names,
//! by two changes made at once. The copy that stands is `share_reports_the_published_permission.rs`
//! beside this file, which drives the same calls over the same router; a second copy of it
//! would assert nothing the first does not.
