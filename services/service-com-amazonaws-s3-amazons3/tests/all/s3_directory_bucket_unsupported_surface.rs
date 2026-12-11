// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty. It carries no test; it stays under
//! `tests/all/` only because the crate's layout check refuses an undeclared file there,
//! and an empty module compiles to nothing.
//!
//! The suite it used to carry — the narrower API surface an S3 Express One Zone
//! (directory) bucket serves, the entity tag a multipart upload leaves on an object in
//! one, and the refusal an expired Express session earns — needs that service alone, so
//! it lives with the crate that owns it, at
//! `services/service-com-amazonaws-s3-amazons3/tests/all/directory_bucket_unsupported_surface.rs`,
//! where it mounts the same router over the same shared engine and drives the same calls.
//! This target links every service crate and every suite in it, so a single-service suite
//! kept here costs the assembled binary nothing is read for.
//!
//! The content is gone rather than the file because this fixer's tool set can write a
//! file but not remove one; the next change to touch this directory should delete it.
