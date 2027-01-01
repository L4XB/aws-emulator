// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: both rules it read are read elsewhere, each over a
//! WIDER table and on a router carrying the same services, and this target's one
//! integration-test binary has to stay inside the link budget — every service crate of the
//! emulator is linked into it, so a suite kept here costs every other suite room.
//!
//! What it read, and where each rule is read now:
//!
//! * RULE 1, a bucket policy statement whose `Principal` names a role being in force on every
//!   session assumed from that role, is the Amazon S3 crate's
//!   `tests/all/role_session_object_authorization.rs`, which drives the same decision on a
//!   router holding that service beside IAM and STS over one engine and spans MORE than this
//!   file did: the session ARN, the role's own ARN, the account root, the wildcard and another
//!   role as the principal spelling, the `Action` and `Resource` elements, and the read, the
//!   `HEAD`, the write, the delete and the two copy operations as the addressed call;
//! * RULE 2, an ABAC pair being a pair of VALUES — the bucket's tag against the calling
//!   session's, with IAM's policy variable substituted from the same request context — is that
//!   crate's `tests/all/bucket_abac_tag_authorization.rs`, which spans the pair, the condition
//!   value's form, the bucket's ABAC status and the operation addressed, with the ABAC status
//!   plane itself in `tests/all/bucket_abac.rs`;
//! * and the CloudFormation half — that the document an `AWS::S3::BucketPolicy` declares is
//!   installed on the bucket, and that a stack update replaces it — is the CloudFormation
//!   crate's `tests/all/bucket_policy_update_and_rename_rollback.rs` beside
//!   `tests/all/stack_declared_resource_policy.rs`; what Amazon S3 then decides against the
//!   installed document is the rule the two suites above read.
