// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty. It carries no test; it stays under
//! `tests/all/` only because the crate's layout check refuses an undeclared file there,
//! and an empty module compiles to nothing.
//!
//! The suite it used to carry — the one `ValidationException` envelope an AIOps refusal
//! states its clauses in, whichever of the two renderings stated them — needs that
//! service alone, so it lives with the crate that owns it, at
//! `services/service-com-amazonaws-aiops-aiops/tests/all/refusal_envelope_is_the_shared_one.rs`,
//! where it mounts the same router over the same shared engine and drives the same calls.
//! This target links every service crate and every suite in it, so a single-service suite
//! kept here costs the assembled binary nothing is read for.
//!
//! The content is gone rather than the file because this fixer's tool set can write a
//! file but not remove one; the next change to touch this directory should delete it.
