// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do:
//! `automod` declares it as a module of this target with nothing in it.
//!
//! The rule it read — that every front door of the shared `elasticloadbalancing` signing
//! name is claimed, and answered, by exactly one service — is pinned by
//! [`super::elb_shared_name_claims_its_own_wire_surface`], the one table of that rule for
//! this family: its dispatch rows (each query API through the shared door, the ELBv2 model
//! under its own key, and the RPC peer's own wire form) are rows of that table, driven
//! through the same whole-router assembly.
