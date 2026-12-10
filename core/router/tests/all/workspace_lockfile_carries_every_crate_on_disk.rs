// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It paired every crate directory on disk with a `Cargo.lock` entry and started no router and
//! called no service, so nothing it reported was about what the emulator answers — a crate the
//! lock does not carry already fails every `--locked` build loudly. That every service crate
//! on disk is assembled into the router is read by
//! `workspace_assembles_every_service_crate_on_disk`, and the lock readers stay in
//! `workspace_lockfile_covers_every_manifest`, where the suites that pin ONE locked copy of
//! each engine crate still read them.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
