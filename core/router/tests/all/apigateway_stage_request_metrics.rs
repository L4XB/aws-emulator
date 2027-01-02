// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — an EMPTY suite, the husk of a second driving, over the whole assembled router, of
//! rules the OWNING crate pins in its own test target, kept because `automod` declares one module
//! per `.rs` file beside it and the tool set that emptied this one can write a file but not remove
//! it.
//!
//! What it held: what a deployed REST stage publishes into the `AWS/ApiGateway` namespace for each
//! request it answered — the count, the error counter of the status class and the published zero of
//! the other, the latency samples — and the per-method opt-in that decides whether it publishes at
//! all.
//!
//! Who holds those rules now: API Gateway's own crate drives the per-request publication and the
//! opt-in over the services it mounts itself, as the husks of this family beside it already record,
//! and CloudWatch's own crate drives what its readers report of a published series.
//!
//! Why it is empty rather than absent: the `core/router/tests/all` binary links every service
//! crate and every router suite, and it stands at the size ceiling the x86-64 release links
//! under — a binary that does not link blocks every release, and the merge gate refuses every fix
//! while it is over. A second driving, through the heaviest harness in this target, of rules the
//! owning crate already pins is the coverage that costs that binary the most and buys the least.
//! The next change able to delete a path should delete this one.
