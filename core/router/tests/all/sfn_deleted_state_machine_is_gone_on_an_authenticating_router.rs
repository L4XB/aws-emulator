// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read that a started `DeleteStateMachine` REACHES the gone state — "a state machine is
//! deleted only when all its executions are completed", after which every read of that ARN
//! answers the modelled `StateMachineDoesNotExist` — on a router that VERIFIES request
//! signatures. That rule is Step Functions' own and needs no second service, so the crate that
//! owns it holds it over wider tables than this file did: its
//! `tests/all/deletion_window_is_observable.rs` reads the span the deletion is observable over,
//! `tests/all/deletion_waits_only_for_unfinished_runs.rs` what the removal waits for,
//! `tests/all/state_machine_deleting_refusals.rs` what a call on a machine mid-teardown is
//! answered, and `tests/all/state_machine_lifecycle.rs` the reads afterwards — each over both
//! workflow types, tagged and untagged creates and several definitions.
//!
//! The axis this file alone added was the authenticating router, which is one rule of the
//! EMULATOR rather than of this service — a hop a handler makes through the emulator's own
//! callback, and a move its clock makes with no request in flight, are accepted on a router
//! that authenticates every request — and this directory re-drove it once per service. The
//! suites that keep it are [`super::rds_s3_export_grant_on_an_authenticating_router`],
//! [`super::sfn_execution_status_change_on_an_authenticating_router`] and
//! [`super::alarm_state_change_reaches_its_queue_on_the_assembled_router`], with
//! [`super::boot_serve`] for the served front door itself.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget the x86-64 release is
//! measured against; the next change able to remove a path should delete it.
