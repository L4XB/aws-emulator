// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — the same move the sibling
//! `apigateway_sns_service_integration` made, and for the same reason.
//!
//! It read what becomes of a single-item write of an `AMAZON_DYNAMODB` data source whose
//! CONDITION did not hold. The OWNING crate reads that rule over more rows, on a router it
//! builds with Amazon DynamoDB and IAM mounted beside AppSync:
//!
//! * the condition a request object states, the refusal the table's own service words when it
//!   does not hold, and what the field then reports, in
//!   `services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/tests/all/graphql_api_dynamodb_conditional_and_delta_log.rs`,
//!   beside `graphql_api_dynamodb_condition_comparison_read_is_weighed.rs` (the grounds a
//!   request states being the grounds the write is weighed on),
//!   `graphql_api_dynamodb_conditional_delete_absorbed.rs` and
//!   `graphql_api_dynamodb_refused_without_naming_the_error.rs` in that same crate;
//! * that a conflicting DELETE has no row for a resolution to supply, in that crate's
//!   `graphql_api_dynamodb_versioned_data_source.rs`, whose merge rows refuse exactly that.
//!
//! What no suite pins now is the one thing that needed a second service at the DATA plane: the
//! `conditionalCheckFailedHandler` whose `Custom` strategy names a function, and the `retry`,
//! `discard` and rejecting verdicts that function may answer with. It belongs in the owning
//! crate beside the rows above, whose test target already mounts AWS Lambda; it is named here
//! so a later change can restore it there rather than in this target.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and the x86-64 release refuses to link a
//! binary whose code reaches further than the limit the merge gate measures — a binary that
//! does not link blocks every release. `automod` declares this as an empty module, which runs
//! no test and compiles to nothing; the next change able to delete a path should delete it.
