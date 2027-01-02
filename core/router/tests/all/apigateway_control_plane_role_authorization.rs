// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — an EMPTY suite, the husk of a second driving, over the whole assembled router, of
//! rules the OWNING crate pins in its own test target, kept because `automod` declares one module
//! per `.rs` file beside it and the tool set that emptied this one can write a file but not remove
//! it.
//!
//! What it held: which identity policy admits a control-plane call of API Gateway, over the
//! operations a client administers an api with.
//!
//! Who holds that rule now: the sibling
//! [`crate::apigateway_control_plane_grant_arn_matching`], which pins which resource ARNs a grant
//! has to name for a control-plane call to be admitted, and
//! [`crate::apigateway_control_plane_front_door`], which pins what the front door answers a call no
//! grant admits; API Gateway's own crate drives the per-operation admission over the services it
//! mounts itself.
//!
//! Why it is empty rather than absent: the `core/router/tests/all` binary links every service
//! crate and every router suite, and it stands at the size ceiling the x86-64 release links
//! under — a binary that does not link blocks every release, and the merge gate refuses every fix
//! while it is over. A second driving, through the heaviest harness in this target, of rules a
//! sibling already pins is the coverage that costs that binary the most and buys the least. The
//! next change able to delete a path should delete this one.
