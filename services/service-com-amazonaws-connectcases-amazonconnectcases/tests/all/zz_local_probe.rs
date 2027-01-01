// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty, and kept only because it cannot be removed from here.
//!
//! This file was a scratch suite, used while fixing this crate's request-bound validation to
//! read what the emulator answered for each candidate request before any assertion was
//! written. The cases it was used for now live in `request_bound_validation.rs` and
//! `field_reference_validation.rs`, which assert the rules over tables rather than printing
//! one run's answers.
//!
//! It holds no test and `automod` compiles it as an empty module, exactly as `zz_probe.rs`
//! beside it does: the tooling these fixes are made with can write a file but cannot delete
//! one. Delete both with the next change that touches this directory.
