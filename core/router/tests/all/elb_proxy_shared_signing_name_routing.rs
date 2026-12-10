// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do:
//! `automod` declares it as a module of this target with nothing in it.
//!
//! The rule it read — that the awsQuery traffic of the shared `elasticloadbalancing` signing
//! name is answered by the ONE model that owns it, in that model's own envelope — is pinned
//! by [`super::elb_shared_name_claims_its_own_wire_surface`], the one table of that rule for
//! this family: its rows (an envelope naming either API version, one naming an action only
//! the ELBv2 model declares, one naming an action both declare, and one naming no version at
//! all) are rows of that table, each asserting the member or namespace that says which model
//! answered.
