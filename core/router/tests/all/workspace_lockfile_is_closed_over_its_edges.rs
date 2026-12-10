// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It walked this workspace's `Cargo.lock` for an edge leading to a package the lock does not
//! hold and started no router and called no service, so nothing it reported was about what the
//! emulator answers — an unclosed lock already fails every `--locked` build loudly. The
//! readers it used stay in `workspace_lockfile_covers_every_manifest`, where the suites that
//! pin ONE locked copy of each engine crate still read them.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
