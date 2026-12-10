// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty. It carries no test; it stays under
//! `tests/all/` only because the crate's layout check refuses an undeclared file there,
//! and an empty module compiles to nothing.
//!
//! The suite it used to carry — the two not-found classes of a Secrets Manager value read
//! are told apart by their message — needs that service alone, and its crate's own test
//! target is automod-rooted now, so it lives with the crate that owns it, at
//! `services/service-com-amazonaws-secretsmanager-secretsmanager/tests/all/secret_value_not_found_classes.rs`,
//! where it mounts the same router over the same shared engine and drives the same
//! calls. This target links every service crate and every suite in it, so a
//! single-service suite kept here costs the assembled binary nothing is read for.
//!
//! The content is gone rather than the file because this fixer's tool set can write a
//! file but not remove one; the next change to touch this directory should delete it.
