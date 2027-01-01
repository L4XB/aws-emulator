// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — retired with
//! [`crate::appsync_js_early_return_carries_the_authorizer_context`], whose note says where the
//! early-return rule is pinned now: the owning crate's own
//! `services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/tests/all/graphql_api_early_return.rs`
//! and `graphql_api_resolver_early_return.rs`, beside `graphql_api_field_authorization.rs` for
//! the fields a call may not reach and the `Unauthorized` error each refused field is reported
//! as.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and the x86-64 release refuses to link a
//! binary whose code reaches further than the limit the merge gate measures — a binary that
//! does not link blocks every release. `automod` declares this as an empty module, which runs
//! no test and compiles to nothing; the next change able to delete a path should delete it.
