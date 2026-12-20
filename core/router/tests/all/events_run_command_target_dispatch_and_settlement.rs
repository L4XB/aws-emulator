// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove a rule target naming a Systems Manager COMMAND document end to end — the command the
//! delivery sends, what Systems Manager reports for it, and what reaches the target's
//! dead-letter queue when the send cannot be made — and now lives, assertion for assertion, at
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/run_command_target_dispatch_and_settlement.rs`.
//!
//! It belongs there: every service it mounts beside EventBridge over one engine (Systems
//! Manager, IAM, Amazon SQS) is one that crate's test target already mounts for its other
//! delivery suites, so the suite runs unchanged while this crate's one integration-test target —
//! which links every service crate and has to stay inside the link budget — no longer compiles
//! a second copy of it.
//!
//! `ssm_automation_events_and_eventbridge_targets` stays here: it spans the OTHER Systems
//! Manager resource kind a rule addresses, beside that service's own published status changes.
