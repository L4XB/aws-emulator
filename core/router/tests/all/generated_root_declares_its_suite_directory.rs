// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read the vendored root of this crate's integration-test target against the directory it
//! declares, and started no router and called no service, so nothing it reported was about
//! what the emulator answers. The rule that this crate's target is rooted at that file, and
//! the declaration rules that decide whether a suite compiles and runs at all, are read by
//! `router_test_target_is_automod_rooted`, `all_rs_declares_each_suite_once` and
//! `every_suite_file_is_declared`, which stay.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
