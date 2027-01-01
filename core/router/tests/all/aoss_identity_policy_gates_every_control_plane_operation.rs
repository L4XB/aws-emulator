// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links.
//!
//! It asked of every OpenSearch Serverless control-plane operation that the identity-based
//! policies in force on the caller's principal decide it ahead of the service, over the
//! documents IAM holds and the session credential STS mints. Both of those crates are the
//! OpenSearch Serverless crate's own dependencies, so its test target mounts all three on one
//! engine and the suite now lives at
//! `services/service-com-amazonaws-opensearchserverless-opensearchserverless/tests/all/\
//! identity_policy_gates_every_control_plane_operation.rs`, whose test target links those
//! three crates alone rather than every service crate this crate's one integration-test target
//! links, whose compiled code has to stay inside the link budget.
