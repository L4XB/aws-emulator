// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite that MOVED.
//!
//! What it held — that the Agent Registry CONTROL plane answers every route its model binds
//! exactly as it does alone while the DATA plane that shares its SigV4 signing name is
//! mounted beside it, and that its own workflow (create a registry, read it back, create two
//! records, submit one, list them under each status, delete both and then the registry) is
//! served through a router carrying both — needs the Agent Registry control and data planes
//! and nothing else: it mounted those two on routers of its own rather than the assembled
//! one. It moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/tests/all/control_served_beside_its_data_plane.rs`,
//! where both planes are mounted over one shared engine exactly as `core/router/src/lib.rs`
//! mounts them — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget:
//! a suite that needs ONE service's planes belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
