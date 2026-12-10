// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite that MOVED.
//!
//! What it held — the skill package a registry record of `agent-registry-control` carries,
//! driven over HTTP — needs that one service and nothing else, so it now lives in that
//! service's own crate, as
//! `services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/tests/all/record_skill_package.rs`,
//! where it is compiled into that crate's own test binary instead of into the one test
//! target that links every service of this workspace.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
