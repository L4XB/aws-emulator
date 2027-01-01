// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — the same move the sibling
//! `apigateway_sns_service_integration` made, and for the same reason.
//!
//! It read what a write through a VERSIONED `AMAZON_DYNAMODB` data source does. The OWNING
//! crate reads that rule over more rows, on a router it builds with Amazon DynamoDB and IAM
//! mounted beside AppSync:
//!
//! * the system attributes a versioned write maintains (`_version` from 1 up, `_lastChangedAt`,
//!   the `_deleted` tombstone a delete leaves), the version a request has to state for a write
//!   to be applied, the `ConflictUnhandled` error and the server's own row a rejecting
//!   configuration reports, what `AUTOMERGE` composes, what a resolver asking for no detection
//!   applies, concurrent writes of one item and the delta sync that answers the rows changed
//!   after a moment, in
//!   `services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/tests/all/graphql_api_dynamodb_versioned_data_source.rs`,
//!   beside `graphql_api_dynamodb_conflict_detection.rs` and
//!   `graphql_api_dynamodb_delta_log_key_texts.rs` in that same crate;
//! * the `syncConfig` a resolver may be created with, every modelled `conflictHandler` value
//!   among them, in that crate's `resolver_sync_config.rs`, `conflict_handler_enum_refusal.rs`
//!   and `refused_resolver_writes.rs`.
//!
//! What no suite pins now is the one thing that needed a second service at the DATA plane: the
//! verdict an invoked `LAMBDA` conflict handler decides a version conflict with — the rejection
//! and the resolution it may answer. It belongs in the owning crate beside the rows above,
//! whose test target already mounts AWS Lambda; it is named here so a later change can restore
//! it there rather than in this target.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and the x86-64 release refuses to link a
//! binary whose code reaches further than the limit the merge gate measures — a binary that
//! does not link blocks every release. `automod` declares this as an empty module, which runs
//! no test and compiles to nothing; the next change able to delete a path should delete it.
