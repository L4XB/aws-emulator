// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do:
//! `automod` declares it as a module of this target with nothing in it.
//!
//! The rule it read — that an UNSIGNED request of the shared `elasticloadbalancing` signing
//! name still has exactly one claimant, resolved from its `Host` label — is pinned by
//! [`super::elb_shared_name_claims_its_own_wire_surface`], the one table of that rule for
//! this family: its unsigned rows (the query root post and the RPC form on the shared
//! endpoint host, and either wire on a host of no service of this family) are rows of that
//! table.
