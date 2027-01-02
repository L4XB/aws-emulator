// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is read by the siblings named below,
//! each over a table of its own.
//!
//! It drove a CloudFront distribution over an Application Load Balancer named as a CUSTOM origin
//! and read two rules off it:
//!
//! * the protocol a custom origin is dialled over — `http-only`, `https-only` and `match-viewer`
//!   crossed with the scheme the viewer dialled, and the `504` for an origin endpoint that
//!   accepts none of it. [`super::cloudfront_apigateway_origin_edge`] reads that rule over all
//!   three policies and both viewer schemes, one origin at a time;
//!   [`super::cloudfront_per_behaviour_origin_protocol`] reads it per BEHAVIOUR, with one
//!   distribution holding two policies at once; and the owning crate's own
//!   `edge_website_endpoint_origin` suite reads `match-viewer` against each viewer scheme. That
//!   the endpoint dialled may be a load balancer's published DNS name is read by
//!   [`super::cloudfront_custom_origin_alb_lambda_target_viewer_headers`], whose one origin is
//!   exactly such a custom origin;
//! * that `Origin$CustomHeaders` — and not CloudFront's network position — is what the load
//!   balancer's `http-header` listener rule admits, which
//!   [`super::cloudfront_vpc_origin_alb_header_rule_at_the_published_edge`] reads over the viewer
//!   through the edge and the direct caller crossed with nothing, a wrong value and the value the
//!   rule requires, and [`super::cloudfront_vpc_origin_over_an_internal_load_balancer`] over the
//!   protocol policies again.
//!
//! Why it is empty rather than deleted: `automod` declares one module per `.rs` file under
//! `tests/all/`, and this target refuses a file it cannot declare — it is to be removed by any
//! change that can delete a path. Why it is empty at all: this one test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release.
