// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned, over the whole
//! per-operation table rather than the one operation it asked about, by the crate that owns
//! it — `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/
//! dynamodb_task_definition_rules.rs`, which reads a `Task` state's payload template against
//! the invoked operation's own required members over both integration families and both
//! query languages.
//!
//! All this suite added was that the ASSEMBLED router applies that same judgement, which is
//! a property of mounting the one `EmulatedService` the crate's own suites drive, and which
//! every other Step Functions suite of this crate exercises in passing.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
