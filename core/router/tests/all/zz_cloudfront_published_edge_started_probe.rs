// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept only because it cannot be deleted.
//!
//! It drove a CloudFront distribution over an application load balancer named as a custom
//! origin against the emulator a customer STARTS. The two rules it was opened for — that a
//! custom origin is dialled over the protocol its `OriginProtocolPolicy` names, and that the
//! load balancer's own header rule is what admits the edge — are driven in process by the
//! sibling this file's own header named,
//! `core/router/tests/all/cloudfront_alb_custom_origin_protocol_policy.rs`, which stays.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! started-emulator probe is the most expensive shape of suite in this directory, so it is
//! where that reach was bought most cheaply. `automod` compiles every file beside it, so this
//! one is still declared; it asserts nothing, on purpose.
