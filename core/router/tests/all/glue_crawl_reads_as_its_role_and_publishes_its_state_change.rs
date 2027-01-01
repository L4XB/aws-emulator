// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links.
//!
//! It drove what a STARTED crawl does — which of its Amazon S3 targets it reads as the crawler's
//! `Role` (and so which tables the walk leaves in the Data Catalog), and the `Glue Crawler State
//! Change` the finished crawl publishes onto the account's default EventBridge bus, fanned out to
//! the targets of every rule whose pattern matches it — over AWS Glue, IAM, Amazon S3, EventBridge
//! and Amazon SQS. Every one of those five is linked by the Glue service crate's own test target
//! (IAM and Amazon SQS are its dependencies; Amazon S3 and EventBridge its dev-dependencies), so
//! it needed none of the other service crates this crate's one integration-test target links.
//!
//! It now lives, row for row and assertion for assertion, at
//! `services/service-com-amazonaws-glue-awsglue/tests/all/crawl_role_boundary_and_state_change.rs`,
//! built on the five-service router that crate's suites already assemble on one engine — so the
//! role-document axis of the walk and the crawl's own state change are asserted exactly as they
//! were here, and nothing this file held is unasserted now.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory, and the x86-64 release
//! refuses to link a binary whose code reaches further than the limit the merge gate measures — a
//! binary that does not link blocks every release, and the gate refuses every fix while it is
//! over. A suite whose services are all linked by ONE service crate's own test target belongs in
//! that crate's test binary. The fixer tool set that wrote this can write a file but not remove
//! one, and `automod` declares one module per `.rs` file under `tests/all/`, so the path stays as
//! an empty module that runs no test and compiles to nothing.
