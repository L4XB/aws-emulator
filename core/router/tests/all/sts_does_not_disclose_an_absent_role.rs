// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that STS never discloses whether a role EXISTS while IAM, the service that
//! owns the role, always does — one role ARN refused `AccessDenied`/403 by `sts:AssumeRole` and
//! reported `NoSuchEntity`/404 by `iam:GetRole` at the same instant, with the refusal ending
//! when IAM holds the role and resuming when the record goes away — and so needed two of the
//! service crates this crate's one integration-test target links, whose compiled code has to
//! stay inside the link budget.
//!
//! That rule now runs, over the same two services on one engine, in the token service's own test
//! target, which links those two crates alone, at
//! `services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/tests/all/absent_role_is_reported_by_iam_and_withheld_by_sts.rs`.
//! Its second rule — that a withheld grant and an absent role are refused in the same words —
//! was already pinned there by `absent_role_assume_refusal.rs`, whose rows span more classes of
//! absence and both credential classes, so it was not carried over twice.
