// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED into the crate that owns the operation it
//! drove.
//!
//! What it held — that `StartMessageMoveTask` is served only to a caller the policies in force
//! permit every action the move performs on the queue it performs it on (the move, the receive
//! and the delete on the source queue, the send on the destination queue), and that a caller
//! holding part of that grant is refused `AccessDenied` at HTTP 403 with IAM's own sentence
//! naming the action and the queue whose grant was missing, with no task recorded — needs
//! Amazon SQS beside the IAM and STS services the principals are made with, and nothing else.
//! Both of those services are dependencies of the Amazon SQS crate already and its own
//! `queue_policy_authorization` harness mounts all three on one shared engine exactly as
//! `core/router/src/lib.rs` mounts them, so the suite moved into
//! `services/service-com-amazonaws-sqs-amazonsqs/tests/all/message_move_task_composite_permissions.rs`,
//! row for row and assertion for assertion — on that harness, so the request builders,
//! the principal makers and the refusal sentence are now written once in that crate rather
//! than a second time here. Nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate and every router suite of the workspace, and its compiled code has to stay
//! inside the size ceiling the x86-64 release links under: a suite whose services the OWNING
//! crate's own test target already mounts belongs in that crate's test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
