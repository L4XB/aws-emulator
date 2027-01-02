// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — an EMPTY suite, the husk of a second driving, over the whole assembled router, of
//! rules the OWNING crates pin in their own test targets, kept because `automod` declares one
//! module per `.rs` file beside it and the tool set that emptied this one can write a file but not
//! remove it.
//!
//! What it held: what a proxy stage makes of the envelope its handler returned — the status, the
//! headers and the body a client is answered with.
//!
//! Who holds those rules now: API Gateway's own crate drives the proxy envelope it renders and what
//! a malformed one is answered with, over the services it mounts itself, and AWS Lambda's own crate
//! drives what a handler returns at all.
//!
//! Why it is empty rather than absent: the `core/router/tests/all` binary links every service
//! crate and every router suite, and it stands at the size ceiling the x86-64 release links
//! under — a binary that does not link blocks every release, and the merge gate refuses every fix
//! while it is over. A second driving, through the heaviest harness in this target, of rules the
//! owning crate already pins is the coverage that costs that binary the most and buys the least.
//! The next change able to delete a path should delete this one.
