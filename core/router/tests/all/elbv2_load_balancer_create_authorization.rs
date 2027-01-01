// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the authorization of Elastic Load Balancing v2's CREATE call,
//! kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: `CreateLoadBalancer` signed as a session whose identity IAM holds documents
//! for, served only where those documents allow `elasticloadbalancing:CreateLoadBalancer` on
//! the load balancer the call would mint, refused HTTP 403 `AccessDenied` with IAM's own
//! sentence otherwise, and no load balancer created by a refused call — over the documents a
//! role may carry (nothing, another service's action, another action of this service, the
//! action on another name, on the one being created, a wildcard, an explicit deny over a
//! wildcard allow).
//!
//! Where the rule stays pinned, as this suite's own header stated before it was retired:
//! `elbv2_target_group_write_authorization.rs` pins the SAME rule — IAM's order deciding an
//! Elastic Load Balancing v2 call made by an STS-minted session, the 403 `AccessDenied` it is
//! refused with, and the write leaving nothing behind — for the calls addressed to a target
//! group that already exists, and owns the request plumbing and the session helper this file
//! read rather than a second copy of them. What is NOT retained, stated plainly: the create's
//! own ARN, which a policy cannot name in advance, as the resource the decision is taken
//! against.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A second call driven through
//! a rule a sibling already pins is where that reach is bought most cheaply. The fixer tool
//! set that wrote this can write a file but not remove one; the next change able to delete a
//! path should delete it.
