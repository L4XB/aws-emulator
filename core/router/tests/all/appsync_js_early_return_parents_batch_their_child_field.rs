// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — retired with
//! [`crate::appsync_js_early_return_carries_the_authorizer_context`], whose note says where the
//! early-return rule is pinned now.
//!
//! What it read beyond that rule — a parent LIST field ended by `runtime.earlyReturn` whose child
//! field is resolved by a BATCHED `AWS_LAMBDA` resolver — keeps both of its halves: the batching
//! itself, the definition forms and the `Resolver$maxBatchSize` groups in the sibling suites
//! [`crate::appsync_lambda_batch_invoke_resolvers`] and
//! [`crate::appsync_batch_invoke_batching_sizes`], which stay, and what an early return makes of a
//! field in the owning crate's own
//! `services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/tests/all/graphql_api_early_return.rs`
//! and `graphql_api_resolver_early_return.rs`. What no suite pins now is the two together — a
//! batched child of parents an early return produced — which belongs beside those rows in the
//! owning crate, whose test target already mounts AWS Lambda.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and the x86-64 release refuses to link a
//! binary whose code reaches further than the limit the merge gate measures — a binary that
//! does not link blocks every release. `automod` declares this as an empty module, which runs
//! no test and compiles to nothing; the next change able to delete a path should delete it.
