// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of rules its named
//! in-process siblings already pin, each over a wider table than this one drove.
//!
//! What it held: CloudFront standard logging v2 driven against the built binary over TLS with
//! request authentication on — viewer requests sent to the `DomainName` a distribution
//! published, and the vended-log pipeline that carries what the edge served into an Amazon S3
//! destination and a Firehose destination, each holding its leg for the window its
//! `BufferingHints` state.
//!
//! Where those rules are asserted now:
//!
//! * [`crate::cloudfront_logging_v2_reaches_a_buffered_firehose_destination`] drives the same
//!   pipeline in process and spans what the buffering of a destination stream generalises over,
//!   and `cloudfront_access_log_projections_join_across_destination_kinds` joins the record one
//!   request leaves in each KIND of destination over that same harness;
//! * the CloudFront crate's own `edge_standard_logging_v2` suite spans the record projection
//!   itself, in the crate that owns it;
//! * that a distribution's published address is a listener this emulator answers on, dialled by
//!   a client holding nothing but the name, is read by `cloudfront_oac_s3_origin_edge` — whose
//!   `is_published_edge_address` this suite called — and by the other edge suites beside it.
//!
//! That the built binary boots, serves over TLS with verified signatures, and makes the nested
//! in-process calls a delivery travels over stays pinned by the started-binary suites beside
//! this one (`cfn_deployed_pipeline_on_a_started_emulator`, which owns the harness they share,
//! and the CloudTrail, SNS, S3-notification and EventBridge legs among them).
//!
//! Why it holds no item rather than keeping its rows: this crate's one integration-test target
//! links every service crate of this workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A second driving of rules siblings already pin over wider tables
//! is where that reach is bought most cheaply. The file stays because `automod` declares one
//! module per `.rs` file beside it and the tooling that emptied this one cannot remove a file;
//! the next change to touch this directory should delete it.
