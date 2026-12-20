// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed ONE service, so its rules are read in the
//! crate that owns what it tests.
//!
//! Every row of it drove AWS Device Farm alone — the whole operation census the model binds,
//! the Project surface that answers from stored state, and the `RemoteAccessSession`
//! operations that answer the scaffold's 501 — naming no resource of another service and
//! needing none mounted beside it. The census and the scaffold refusals are read in
//! `services/service-com-amazonaws-devicefarm-devicefarm-20150623/tests/all/projects.rs`,
//! over the same rows and through that crate's own wire harness, beside the create-then-read
//! round trip it already pinned there.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
