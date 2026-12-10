// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It paired each member manifest's dependency edges with the ones its `Cargo.lock` entry
//! records and started no router and called no service, so nothing it reported was about what
//! the emulator answers — and an edge the lock does not record already fails every `--locked`
//! build loudly, which is how this workspace is built and tested. The lock readers it used
//! stay in `workspace_lockfile_covers_every_manifest`, where the suites that pin ONE locked
//! copy of each engine crate still read them.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
