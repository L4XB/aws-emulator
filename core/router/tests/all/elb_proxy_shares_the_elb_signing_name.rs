// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do:
//! `automod` declares it as a module of this target with nothing in it.
//!
//! The rule it read — that the `elasticloadbalancing` signing name three services publish
//! resolves to EXACTLY ONE claimant per request — is pinned by
//! [`super::elb_shared_name_claims_its_own_wire_surface`], the one table of that rule for
//! this family: the rows this file held (the shared front door signed for the shared name,
//! the same door reached unsigned by its host label, and the ELBv2 model under the routing
//! key that names it) are rows of that table, asserted there over both the claim predicate
//! of each service and the whole assembled router.
