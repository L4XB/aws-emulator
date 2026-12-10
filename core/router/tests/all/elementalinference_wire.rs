// SPDX-License-Identifier: CC0-1.0

//! The wire the Elemental Inference suites drove is the service crate's own harness now,
//! at
//! `services/service-com-amazonaws-elementalinference-elementalinference/tests/all/harness.rs`,
//! with the bodies those suites build beside them in `tests/all/new_resources/wire.rs`.
//!
//! The suites that used this module moved with it (see
//! `elementalinference_function_lifecycle.rs`): each drives one service, so none of them
//! needs the assembled router, and the plumbing they shared is already written once in
//! that crate.
