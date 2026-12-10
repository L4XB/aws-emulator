// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do:
//! `automod` declares it as a module of this target with nothing in it.
//!
//! The rule it read — that the first path segment of a request, not the shared
//! `elasticloadbalancing` signing name every AWS SDK of the family signs, decides which of
//! the three services serves it — is pinned by
//! [`super::elb_shared_name_claims_its_own_wire_surface`], the one table of that rule for
//! this family, whose rows differ in the wire, the endpoint host, the operation addressed and
//! the service that owns the request, at both the claim and the dispatch layer.
