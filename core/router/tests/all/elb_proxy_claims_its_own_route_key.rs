// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do:
//! `automod` declares it as a module of this target with nothing in it.
//!
//! The rule it read — that under the one `elasticloadbalancing` signing name every request
//! reaches exactly one service, told apart by the wire surface it addresses — is pinned by
//! [`super::elb_shared_name_claims_its_own_wire_surface`], the one table of that rule for
//! this family: its rows drive the RPC envelope that names the peer and the query envelope at
//! either API version through the whole assembled router, which is the layer this file read.
