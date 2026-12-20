// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — a client creating an IAM role and then a Transfer Family user on the ARN
//! that create answered, with every user-scoped path resolving the user, `DeleteUser`
//! releasing it and `DeleteRole` releasing the role — needs Transfer Family and IAM and
//! nothing else: it mounted the assembled router only to reach those two. It moved
//! unchanged, assertion for assertion and row for row, into
//! `services/service-com-amazonaws-transfer-transferservice/tests/all/user_built_on_an_iam_role.rs`,
//! where both services are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them (that crate already depends on IAM, whose store its
//! authorization gate reads) — so nothing it asserted is unasserted now.
//!
//! It moved rather than stayed because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget:
//! a suite two crates' test targets can see belongs in one of theirs.
//!
//! The file stays for the one line below. Sibling suites written before `all/query_wire.rs`
//! existed reach the form encoder through THIS module's path
//! (`crate::transfer_user_with_iam_role::form_encode`), and the re-export keeps those paths
//! resolving to the single shared implementation instead of letting a second copy be
//! written. A change that migrates those siblings onto `crate::query_wire` directly should
//! delete this file.

pub(crate) use crate::query_wire::form_encode;
