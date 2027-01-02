// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — an EMPTY suite, the husk of a second driving, over the whole assembled router, of
//! rules the OWNING crate pins in its own test target, kept because `automod` declares one module
//! per `.rs` file beside it and the tool set that emptied this one can write a file but not remove
//! it.
//!
//! What it held: a Lambda handler reading API Gateway's own control plane from inside a running
//! invocation and describing the REST api it was deployed behind.
//!
//! Who holds those rules now: API Gateway's own crate drives what a describe reports of a stored
//! api, and AWS Lambda's own crate drives that a running handler's in-process calls reach the
//! services mounted beside it — the same pair the husk of
//! [`crate::apigateway_in_function_listing_page_member`] beside this one already records.
//!
//! Why it is empty rather than absent: the `core/router/tests/all` binary links every service
//! crate and every router suite, and it stands at the size ceiling the x86-64 release links
//! under — a binary that does not link blocks every release, and the merge gate refuses every fix
//! while it is over. A second driving, through the heaviest harness in this target, of rules the
//! owning crate already pins is the coverage that costs that binary the most and buys the least.
//! The next change able to delete a path should delete this one.
