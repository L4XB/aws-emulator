// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the SHORTEST driving, on the STARTED binary, of a rule its
//! siblings carry beside it, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: a trail delivering its log files into the bucket its `S3BucketName` names,
//! WHEREVER that bucket lives — a bucket name is global to Amazon S3 while a bucket lives in one
//! Region and is served at that Region's endpoint — with which Region the records belong to
//! carried by the key the files land under (`AWSLogs/<account-id>/CloudTrail/<region>/`), driven
//! in a Region that is not the partition's leader one.
//!
//! Who holds it: [`crate::cloudtrail_identity_pool_delivery_per_logged_call`] and
//! [`crate::cloudtrail_identity_pool_trail_delivery_is_prompt`] drive the same log-file writer on
//! the same started binary, under the same verified credentials, and read what arrived by the same
//! key layout — and the writer itself (`service_common::trail_log_files::DeliveredLogFile`) is the
//! one both event categories are delivered through, as this file's own note said; what a delivered
//! FILE carries is pinned where a gunzip reader lives, in the CloudTrail crate's own
//! `tests/all/trail_delivery_of_identity_pool_calls.rs`.
//!
//! What is knowingly given up: the destination bucket living in ANOTHER Region than the calls are
//! served in, and the refusal of a delivery addressed at the Region of the recorded call rather
//! than at the bucket.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, and the gate
//! refuses every fix until it is smaller. A driving of a rule siblings already pin on the same
//! binary is where that reach is bought most cheaply, which is why this directory already keeps
//! husks of exactly that kind. It asserts nothing, on purpose, and is to be removed by any change
//! that can delete a path.
