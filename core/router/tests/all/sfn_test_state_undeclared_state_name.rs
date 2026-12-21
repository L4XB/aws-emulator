// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests,
//! as `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/
//! test_state_undeclared_state_name.rs`, unchanged row for row.
//!
//! It needed ONE service — `TestState` runs the submitted state in process and calls
//! nothing else — so nothing it read required the assembled emulator. The file is left
//! without items because this crate's one integration-test target links every service
//! crate, and its compiled code has to stay inside the link budget.
