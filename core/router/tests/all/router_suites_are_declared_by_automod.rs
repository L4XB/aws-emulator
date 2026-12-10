// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It classified every crate of this workspace by the kind of root its integration-test target
//! carries, and started no router and called no service, so nothing it reported was about what
//! the emulator answers. The rule that this crate's own target is `automod`-rooted is read by
//! `router_test_target_is_automod_rooted`, and the declaration rules that decide whether a
//! suite compiles and runs at all (each suite declared exactly once, each declaration naming a
//! file that exists, every crate carrying a root that compiles its suites, every suite file
//! being declared) are read by `all_rs_declares_each_suite_once` and
//! `every_suite_file_is_declared`, which stay.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
