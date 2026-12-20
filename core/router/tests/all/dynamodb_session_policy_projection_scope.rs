// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — a projection-scoped inline session policy deciding each DynamoDB data-plane
//! read against the `dynamodb:Select`, `dynamodb:Attributes` and `dynamodb:LeadingKeys` values
//! the request itself carries, with the two controls (the same grant unconditioned, and a
//! session no mint scoped) beside it — needs IAM, STS and DynamoDB and nothing else: it
//! mounted those three on a router of its OWN rather than the assembled one. It moved
//! unchanged, row for row and assertion for assertion, into
//! `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/session_policy_projection_scope.rs`,
//! where the same three services are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — the assembly that crate's own
//! `global_request_condition_keys` and `export_and_import_s3_authorization` suites already
//! drive — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures: a binary that does not link blocks
//! every release.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
