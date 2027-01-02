// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — an EMPTY suite, the husk of a second driving, over the whole assembled router, of
//! rules the OWNING crate pins in its own test target, kept because `automod` declares one module
//! per `.rs` file beside it and the tool set that emptied this one can write a file but not remove
//! it.
//!
//! What it held: which refusal class a fan-out to many connections answers per connection.
//!
//! Who holds those rules now: API Gateway v2's own crate drives the refusal each connection state
//! answers with over the services it mounts itself, and the sibling
//! [`crate::apigatewaymanagementapi_connections_decision_order`] pins the order those decisions are
//! taken in.
//!
//! Why it is empty rather than absent: the `core/router/tests/all` binary links every service
//! crate and every router suite, and it stands at the size ceiling the x86-64 release links
//! under — a binary that does not link blocks every release, and the merge gate refuses every fix
//! while it is over. A second driving, through the heaviest harness in this target, of rules the
//! owning crate already pins is the coverage that costs that binary the most and buys the least.
//! The next change able to delete a path should delete this one.
