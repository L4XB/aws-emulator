// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do:
//! `automod` declares it as a module of this target with nothing in it.
//!
//! The rule it read — that a service declaring an RPC protocol under a shared signing name
//! claims only the requests naming it on that protocol's path, leaving the awsQuery root post
//! to the front door that owns the name — is pinned by
//! [`super::elb_shared_name_claims_its_own_wire_surface`], the one table of that rule for
//! this family, which asks every service of the name on each wire form and names the one
//! claimant each row must have.
