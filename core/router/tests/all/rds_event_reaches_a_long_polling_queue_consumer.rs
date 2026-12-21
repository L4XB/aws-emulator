// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of one rule, kept because `automod` declares
//! one module per `.rs` file under `tests/all/` and this target refuses a file it cannot
//! declare.
//!
//! It drove the Amazon RDS -> EventBridge -> Amazon SQS chain once more, with the consumer of
//! the targeted queue PARKED in a long poll when the publication was made. Both halves of that
//! are pinned, each over a wider table than this file held:
//!
//! * the ROUTING of the publication — one envelope onto the account's default bus in the
//!   instance's Region, delivered to the targets of every rule whose pattern agrees with each
//!   field it pins and to no rule that differs in any one field, and matched by the pattern a
//!   rule holds now — is [`crate::rds_reboot_event_near_miss_rules`], over the table of fields
//!   a near-miss rule can differ in and on an authenticating router as well as a plain one;
//! * the HAND-OVER to a consumer already waiting — `WaitTimeSeconds` bounds how long a receive
//!   waits for a message to arrive, never how long an arriving message takes to be handed over
//!   — is read for this very bus-to-queue shape by the EC2 crate's own
//!   `tests/all/volume_notification_long_poll.rs`, and for the receive itself by the Amazon SQS
//!   crate's `tests/all/message_lifecycle.rs` and
//!   `tests/all/receive_delivers_available_messages.rs`.
//!
//! Why it is empty: this one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! second driving of a rule a sibling already pins over a wider table is the first thing to go.
//! The file is left without items because this fixer's tool set can write a file but not
//! remove one; the next change to touch this directory should delete it.
