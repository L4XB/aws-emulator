// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do:
//! `automod` declares it as a module of this target with nothing in it.
//!
//! The rule it read — that the `rpcv2Cbor` peer of the shared `elasticloadbalancing` signing
//! name claims exactly the requests its own wire form names it in, and declines every other
//! request of that name — is pinned by
//! [`super::elb_shared_name_claims_its_own_wire_surface`], the one table of that rule for
//! this family: its rows (the RPC form naming the peer, the query wire of the same name, a
//! form naming another service, and the peer's own form under another key of the family) are
//! rows of that table.
