// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do:
//! `automod` declares it as a module of this target with nothing in it.
//!
//! The rule it read — that an unsigned request of the shared `elasticloadbalancing` signing
//! name is claimed on the PATH its wire protocol publishes rather than on the host label that
//! resolved its key, so the endpoint key widens how a service may be ADDRESSED and not what
//! it claims — is pinned by [`super::elb_shared_name_claims_its_own_wire_surface`], the one
//! table of that rule for this family: its unsigned rows on the shared endpoint host, on the
//! RPC peer's own endpoint host and on a host of neither are rows of that table.
