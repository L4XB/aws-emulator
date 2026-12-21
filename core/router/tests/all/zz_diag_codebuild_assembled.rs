// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It was added under a diagnostic name while the CodeBuild build run was being traced across
//! the ASSEMBLED emulator, and the rule it ended up carrying — that a build of a project whose
//! buildspec declares a `reports` section reaches a terminal status and mints that group's run
//! — now lives under its own name in
//! `codebuild_assembled_build_mints_its_declared_report.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget. It follows the same
//! pattern as `zz_diag_codebuild_hang.rs`, retired beside it.
