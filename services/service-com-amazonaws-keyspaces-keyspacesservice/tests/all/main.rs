// SPDX-License-Identifier: CC0-1.0

//! Single integration-test target for this crate.
//!
//! Every `tests/all/<name>.rs` beside this file is compiled as a suite by the line
//! below; nothing has to be declared, and a suite left at the top level of `tests/`
//! fails the build.

automod::dir!("tests/all");
