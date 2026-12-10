// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do:
//! `automod` declares it as a module of this target with nothing in it.
//!
//! The two layers it asserted — the claim predicate of each service signing as
//! `elasticloadbalancing` and the whole assembled router's answer for the same requests — are
//! pinned by [`super::elb_shared_name_claims_its_own_wire_surface`], the one table of that
//! rule for this family, which carries both halves over one set of rows: its query rows at
//! each API version, its RPC rows naming the peer and naming a service the family does not
//! hold, and the paths no model of the name binds.
