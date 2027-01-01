// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: both halves of what it read are read elsewhere, each
//! over a WIDER table, and this target's one integration-test binary has to stay inside the
//! link budget — the whole emulator's service crates are linked into it, so a suite kept here
//! costs every other suite room.
//!
//! What it read: that Amazon S3 decides a signed object read against the UNION of the
//! identity-based documents in force on the calling principal and the bucket's own policy, and
//! that the verdict IAM's own simulator reports for that principal, action and object is the
//! one Amazon S3 enforces.
//!
//! Where each half is read now:
//!
//! * the enforcement — the union itself, over WHERE the grant sits, how its `Action` and
//!   `Resource` elements are spelled, which principal spelling a bucket-policy statement
//!   reaches the caller by, which action a read of a version asks for, and the `HEAD` of the
//!   same object — is the Amazon S3 crate's `tests/all/object_read_policy_union.rs`, on a
//!   router holding that service beside IAM over one engine, with the refusal sentence and the
//!   per-action half beside it in that crate's `tests/all/identity_authorization.rs`;
//! * the SIMULATION of the same union — IAM's own verdict for a principal, an action and a
//!   resource with a resource-based document supplied — is the identity crate's
//!   `tests/all/simulated_resource_policy.rs`.
