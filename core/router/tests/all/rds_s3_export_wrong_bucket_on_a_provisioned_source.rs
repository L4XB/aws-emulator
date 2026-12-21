// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of one rule, kept because `automod` declares
//! one module per `.rs` file under `tests/all/` and this target refuses a file it cannot
//! declare.
//!
//! It drove `StartExportTask` with an export role whose S3 grant is scoped to ONE bucket while
//! the request names another. That rule — the calls an export makes on its destination are
//! authorized on the bucket the REQUEST names, so a role granted them on one bucket only is
//! refused `IamRoleMissingPermissions` naming the first of those calls
//! (`s3:GetBucketLocation`) for every other destination and accepted on the bucket its grant
//! covers, with the started task reported by `DescribeExportTasks` — is pinned over a WIDER
//! table by [`crate::rds_s3_export_destination_grant_sets`], which crosses it with the policy
//! set the grant lives in (inline, attached) and with every spelling `KmsKeyId` publishes, and
//! again by [`crate::rds_s3_export_grant_on_an_authenticating_router`] on a router that
//! verifies every signature. That an export runs over a source this control plane provisioned
//! itself, and really writes its objects, is [`crate::rds_s3_snapshot_export_flow`] and
//! [`crate::rds_s3_seeded_export_manifest_in_s3`].
//!
//! Why it is empty: this one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! second driving of a rule a sibling already pins over a wider table is the first thing to go.
//! The file is left without items because this fixer's tool set can write a file but not
//! remove one; the next change to touch this directory should delete it.
