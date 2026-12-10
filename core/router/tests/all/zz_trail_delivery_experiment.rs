// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of an experiment, kept because `automod` declares one module per
//! `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It watched what a logging trail delivers into its bucket for each served call on the started
//! binary. The trail-delivery surface — the key layout, the gzip stream a consumer of the bucket
//! reads back and the delivery the trail reports — is pinned by
//! [`crate::cloudtrail_identity_pool_trail_delivery_at_the_bucket_root`], which reads a delivered
//! file back through the bucket; this file re-drove it for a second and third call.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The probes of this
//! directory are where that reach is bought most cheaply. It asserts nothing, on purpose.
