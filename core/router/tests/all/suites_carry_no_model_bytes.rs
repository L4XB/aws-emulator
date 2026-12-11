// SPDX-License-Identifier: CC0-1.0

//! Empty on purpose, and declared because the build refuses a file under `tests/all/` that no
//! `mod` names.
//!
//! The suite here read the suite files of this target for an embedded Smithy model — bytes a
//! suite has no business carrying. It never called the emulator, and a model a suite embedded
//! would show up in the very measurement that removed this file: the code and read-only data
//! of this test target, which the x86-64 link has to fit.
//!
//! The code of this test target is what that link measures, and it is the largest crate in the
//! binary, so a reader of a rule the link itself reports was removed rather than kept.
