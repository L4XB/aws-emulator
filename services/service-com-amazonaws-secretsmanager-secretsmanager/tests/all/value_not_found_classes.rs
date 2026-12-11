// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — this file is intentionally empty. It carries no test; it stays under
//! `tests/all/` only because the crate's layout check refuses an undeclared file there,
//! and an empty module compiles to nothing.
//!
//! The suite it was written to hold — the two not-found classes of a Secrets Manager
//! value read are told apart by their message — reached this crate twice at once: it was
//! moved out of the router's single-service suites here and, on mainline, into
//! `secret_value_not_found_classes.rs` beside this file. That one is the copy the crate
//! keeps; two copies of one suite would drift apart, so this one holds nothing.
//!
//! The content is gone rather than the file because this fixer's tool set can write a
//! file but not remove one; the next change to touch this directory should delete it.
