// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — the same move the sibling
//! `apigateway_sns_service_integration` made, and for the same reason.
//!
//! It read the value an APPSYNC_JS handler ends a step with — `runtime.earlyReturn(value)` in a
//! request handler, the value a response handler returns — being the field's value whatever it
//! was computed from, including a member of what a Lambda AUTHORIZER published about the caller,
//! and the reuse window such a decision is held for. The OWNING crate pins each half over its
//! own rows:
//!
//! * what an early return makes of a field, in
//!   `services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/tests/all/graphql_api_early_return.rs`
//!   and `graphql_api_resolver_early_return.rs` — the crate's two tables of that rule, over the
//!   request and the response half of a resolver and of a pipeline function;
//! * what a Lambda authorizer publishes about a caller and what a handler then reads as
//!   `ctx.identity`, beside the window a decision is reused for, in that crate's
//!   `event_api_lambda_authorizer.rs` (its `authorizerResultTtlInSeconds` rows included), with
//!   `graphql_api_lambda_invocation_type.rs` for the invocation the API makes of that function.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and the x86-64 release refuses to link a
//! binary whose code reaches further than the limit the merge gate measures — a binary that
//! does not link blocks every release. `automod` declares this as an empty module, which runs
//! no test and compiles to nothing; the next change able to delete a path should delete it.
