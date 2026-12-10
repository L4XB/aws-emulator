// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do:
//! `automod` declares it as a module of this target with nothing in it.
//!
//! The rule it read — that each service signing as `elasticloadbalancing` claims only the
//! requests its own wire surface names it in, so no request has two claimants and none is
//! left unclaimed where one was due — is pinned by
//! [`super::elb_shared_name_claims_its_own_wire_surface`], the one table of that rule for
//! this family: its rows (the query root post under each key of the family, the RPC form on
//! an endpoint host and on a bare socket, a form naming a service no model of the name is,
//! and an unsigned request on a host of neither) are rows of that table.
