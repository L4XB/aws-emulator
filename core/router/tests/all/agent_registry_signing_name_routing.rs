// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite that MOVED.
//!
//! What it held — which of the Agent Registry's two planes claims a request carrying the
//! SigV4 signing name they share, over both endpoint hosts, both planes' routes, a route
//! neither model binds and the skill-package download space, and that no such request is
//! ever answered by the router's own `AmbiguousService`/`UnknownService` refusals — needs
//! the Agent Registry control and data planes and nothing else: it mounted those two on a
//! router of its own rather than the assembled one. It moved unchanged, assertion for
//! assertion, into
//! `services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/tests/all/signing_name_routing.rs`,
//! where both planes are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget:
//! a suite that needs ONE service's planes belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
