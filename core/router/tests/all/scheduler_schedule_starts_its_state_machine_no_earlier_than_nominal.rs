// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a three-service suite that MOVED into the crate that owns the
//! schedules it drove.
//!
//! What it held — that an EventBridge Scheduler schedule whose target is a Step Functions
//! state machine starts that machine's execution NO EARLIER than the instant its
//! `ScheduleExpression` names, read in the schedule's own zone, with a `Mode=FLEXIBLE` window
//! opening AT that instant and extending forward only, and with the occurrence's own instant
//! handed to the target as its scheduled time — needs EventBridge Scheduler, Step Functions
//! and IAM, and nothing else. All three are mounted by the EventBridge Scheduler crate's own
//! test target already, so the suite moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-scheduler-awschronosservice/tests/all/state_machine_target_starts_no_earlier_than_nominal.rs`,
//! where the three are mounted on one shared engine exactly as `core/router/src/lib.rs`
//! mounts them — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate and every router suite of the workspace, and its compiled code has to stay
//! inside the size ceiling the x86-64 release links under: a suite whose services the OWNING
//! crate's own test target already mounts belongs in that crate's test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
