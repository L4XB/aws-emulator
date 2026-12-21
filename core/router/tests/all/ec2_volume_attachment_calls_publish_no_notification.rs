// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a whole-router driving of a rule its crate-local siblings pin.
//!
//! What it held: which calls on an EBS volume publish an `EBS Volume Notification` — the
//! volume coming into being and the volume leaving the account, published once onto the
//! account's default EventBridge bus as `aws.ec2` / `EBS Volume Notification`, while a call
//! that only changes which instance holds the volume and SUCCEEDS publishes nothing — driven
//! over the whole mounted service set with an attach, a forced detach and a rule re-patterned
//! onto a call that is published.
//!
//! The rule itself stays asserted, over wider tables, in the crate that owns it, with
//! EventBridge and Amazon SQS mounted beside Amazon EC2 on one engine:
//! `services/service-com-amazonaws-ec2-amazonec2/tests/all/volume_create_notifications.rs` and
//! `volume_delete_notifications.rs` pin the lifecycle outcomes that ARE published, and
//! `volume_notification_long_poll.rs` pins the negative leg this suite existed for — an attach
//! and a detach that succeed publish nothing, so a consumer watching the queue is handed no
//! message for them. That an in-process publication addressed to the `events` key is claimed
//! and routed by the right mounted model with every service mounted is one rule, held by the
//! whole-router event suites that remain beside this one.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a further driving
//! of a rule its siblings pin over wider tables is the first thing to go.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
