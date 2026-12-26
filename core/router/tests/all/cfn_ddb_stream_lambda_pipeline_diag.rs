// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one more driving of the refused-resource rule, kept because
//! `automod` declares one module per `.rs` file under `tests/all/` and nothing in this checkout
//! can delete a path.
//!
//! It drove the rule that a stack whose create could not make one of its declared resources
//! records that resource's own failure as a stack event — `CREATE_FAILED` under the failing
//! resource's `LogicalResourceId`, carrying the `ResourceStatusReason` the owning service refused
//! it with — before the stack settles in its terminal rollback status, over three declarations of
//! the pipeline [`crate::cfn_ddb_stream_lambda_pipeline`] deploys.
//!
//! Every row it drove is read in the CloudFormation crate's own test target, which is where that
//! rule is stated and spanned service by service
//! (`services/service-com-amazonaws-cloudformation-cloudformation/tests/all/`):
//!
//! * the mapping over an event source nothing created —
//!   `lambda_event_source_mapping_refused_reason.rs`, over six of AWS Lambda's own refusals of a
//!   declared mapping, at the create and at the update, and in two refusal classes;
//! * the table keyed on an attribute its `AttributeDefinitions` do not define —
//!   `dynamodb_table_key_schema_declaration.rs`, over the table's own key and its indexes, with
//!   Amazon DynamoDB's own sentence;
//! * the function asking for a runtime AWS Lambda does not offer —
//!   `lambda_function_refused_runtime_reason.rs`, added by the change that emptied this file, with
//!   the accepted control beside it.
//!
//! The same target carries twelve further `*_refused_resource_sdk_diagnostic` suites of the same
//! rule, and the five sibling husks of this family beside this file point there as well.
//!
//! Why it is empty: this crate's one integration-test target links every service crate and every
//! router suite, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release, and the
//! gate refuses every fix until it is smaller. A suite whose rows a crate target that CAN carry
//! them reads is where that reach is bought most cheaply.
