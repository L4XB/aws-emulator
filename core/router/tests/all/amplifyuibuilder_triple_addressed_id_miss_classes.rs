// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty. It carries no test; it stays under
//! `tests/all/` only because the crate's layout check refuses an undeclared file there,
//! and an empty module compiles to nothing.
//!
//! The suite it used to carry — which refusal every Amplify UI Builder operation
//! addressed by (`appId`, `environmentName`, `id`) answers for an id that does not
//! resolve there — needs that service alone, and its crate's own test target is
//! automod-rooted now, so it lives with the crate that owns it, at
//! `services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/tests/all/triple_addressed_id_miss_classes.rs`,
//! where it mounts the same router over the same shared engine and drives the same
//! calls. This target links every service crate and every suite in it, so a
//! single-service suite kept here costs the assembled binary nothing is read for.
//!
//! The content is gone rather than the file because this fixer's tool set can write a
//! file but not remove one; the next change to touch this directory should delete it.
