// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving whose two halves are each read elsewhere, kept
//! because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! It drove the `ResourceName` half of a management record over AWS Lambda: that a record names
//! the resources its call acted on, so a `LookupEvents` filtered on a function's name or ARN
//! answers the calls that addressed it and none of the calls that addressed another. Both
//! halves are read without this target:
//!
//! * which resources a Lambda record NAMES, per operation, is
//!   `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/management_event_resource_names.rs`,
//!   whose test target links that crate alone;
//! * what a `ResourceName` lookup then SELECTS — the folding of the two forms of one
//!   identifier, every attribute key a lookup filters on, and a resource nothing addressed — is
//!   the CloudTrail crate's own
//!   `services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/tests/all/recorded_resources_a_call_references.rs`,
//!   `trail_resource_identifier_forms.rs` and `lookup_event_filters.rs`, whose test target
//!   links that crate alone.
//!
//! The cross-service leg it stood on — Lambda's calls recorded in the one shared
//! management-event log and read back through `cloudtrail:LookupEvents` over the assembled
//! router, every page of the lookup walked — is still driven by the sibling
//! [`crate::cloudtrail_lambda_management_events`].
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A driving whose halves are
//! each read elsewhere is where that reach is bought most cheaply, which is why this directory
//! already keeps husks of exactly that kind. It asserts nothing, on purpose, and is to be
//! removed by any change that can delete a path.
