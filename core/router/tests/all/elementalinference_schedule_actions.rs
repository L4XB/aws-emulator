// SPDX-License-Identifier: CC0-1.0

//! The Elemental Inference SCHEDULE ACTION suite now lives in the service's own crate, at
//! `services/service-com-amazonaws-elementalinference-elementalinference/tests/all/new_resources/schedule_actions.rs`.
//!
//! It drives one service, so it belongs beside that service's other suites rather than in
//! the router's test binary, which links every service crate and every suite here (see
//! `elementalinference_function_lifecycle.rs`).
