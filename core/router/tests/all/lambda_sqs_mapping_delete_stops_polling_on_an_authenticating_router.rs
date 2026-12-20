// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read what DELETING an Amazon SQS event source mapping does — from the instant the delete
//! is accepted no pass of that mapping polls again, a further call on it answers the modelled
//! `ResourceNotFoundException` and a read still reports the `Deleting` state until the removal
//! the clock owes falls due — on a router that VERIFIES request signatures. The crate that owns
//! the mapping holds that rule over wider tables than this file did: its
//! `tests/all/sqs_event_source_delete_stops_polling.rs` reads the polling that stops,
//! `tests/all/event_source_mapping_teardown_refusals.rs` the calls refused afterwards,
//! `tests/all/deleted_queue_mapping_absence_window.rs` the absence over a window, and
//! `tests/all/queue_mapping_relay_under_its_written_role.rs` the delivery under the role the
//! poller reads as — and [`super::lambda_sqs_mapping_relay_on_a_started_emulator`] drives the
//! relay on the STARTED emulator.
//!
//! The axis this file alone added was the authenticating router, which is one rule of the
//! EMULATOR rather than of these services — the calls a poller and a running handler make
//! through the emulator's own callback are accepted on a router that authenticates every
//! request — and this directory re-drove it once per service. The suites that keep it are
//! [`super::rds_s3_export_grant_on_an_authenticating_router`],
//! [`super::sfn_execution_status_change_on_an_authenticating_router`] and
//! [`super::alarm_state_change_reaches_its_queue_on_the_assembled_router`], with
//! [`super::boot_serve`] for the served front door itself.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget the x86-64 release is
//! measured against; the next change able to remove a path should delete it.
