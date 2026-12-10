// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do:
//! `automod` declares it as a module of this target with nothing in it.
//!
//! The claim table it held — every service of the `elasticloadbalancing` signing name asked
//! which of them claims a request, across a credential scope, a presigned query scope and an
//! unsigned request's host label, on each endpoint host of the family and on one of neither —
//! is pinned by [`super::elb_shared_name_claims_its_own_wire_surface`], the one table of that
//! rule for this family, which carries those rows and drives them through the whole router as
//! well.
