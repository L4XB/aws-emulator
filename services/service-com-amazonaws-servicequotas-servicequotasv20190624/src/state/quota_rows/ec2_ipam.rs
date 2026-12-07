// SPDX-License-Identifier: CC0-1.0

//! Amazon VPC IP Address Manager's published default-quota catalog, under the `ec2-ipam`
//! service code.

use super::*;

/// Amazon VPC IP Address Manager's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `ec2-ipam` service code, which states
/// the `QuotaCode` each quota is published under, the name AWS words it with, the sentence
/// AWS publishes for it where that listing states one, its limit and its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it, with the members that
/// listing states for it. The other quotas that listing carries — the ones under a code
/// whose published name and limit no source available here states — are left to the
/// default-quota-set gap rather than published under a guessed fact.
pub(in crate::state) fn ec2_ipam_quotas() -> Vec<QuotaRow> {
    vec![
        // The CONTIGUOUS-BLOCK plane of the IPv4 address space, the row this service's
        // listing publishes first, under the name AWS words it with — reproduced with its
        // own abbreviation, since the name is what a client matching on `QuotaName` finds
        // the quota by — and with the sentence that names the Region the blocks are
        // allocated in.
        quota("Max IPv4 Contig Blocks", 2.0)
            .code("L-E9C7F47C")
            .describe(
                "The maximum number of IPv4 contiguous blocks that you can allocate in \
                 this region.",
            ),
        // The pool-DEPTH plane: how deep one IPAM pool may be nested, published as
        // adjustable, with the sentence that states the depth rather than a count of
        // resources.
        quota("IPAM pool depth", 10.0)
            .code("L-047C0565")
            .describe("The maximum depth of pools in IPAM."),
        // The CIDR plane of ONE pool and the pool plane of ONE scope, both published as
        // adjustable: the two planes a client nesting pools and allocating CIDRs reads,
        // each with the sentence AWS publishes under its own code — worded around what the
        // plane bounds (the CIDRs provisioned to a pool, the pools held in a scope).
        quota("CIDRs per IPAM pool", 50.0)
            .code("L-0BC051D6")
            .describe("The maximum number of CIDRs you can provision to an IPAM pool."),
        quota("Pools per IPAM scope", 50.0)
            .code("L-7319AFC3")
            .describe("The maximum number of pools you can have in a scope in IPAM."),
        // The contiguous-BLOCK SIZE planes of the two address families: the prefix length
        // one allocation may be, published as NOT adjustable. These are SIZES rather than
        // counts, and each carries the sentence AWS publishes under its own code, worded
        // around the size of the blocks of its own address family.
        quota("Max IPv4 Contig Block Size", 28.0)
            .code("L-9661390E")
            .fixed()
            .describe(
                "The maximum size of IPv4 contiguous blocks that you can allocate in this \
                 region.",
            ),
        quota("Max IPv6 Contig Block Size", 52.0)
            .code("L-67900804")
            .fixed()
            .describe(
                "The maximum size of IPv6 contiguous blocks that you can allocate in this \
                 region.",
            ),
        // The planes of ONE IPAM and of the Region it is created in: the scopes an IPAM
        // admits and the resource-discovery associations it may hold, both published as
        // adjustable, beside the IPAMs a Region admits at all, which AWS publishes as NOT
        // adjustable. Only the scope row's own published sentence is among the data
        // available here, so the other two carry none rather than one worded here — this
        // service words each sentence around the plane the quota bounds, so no template
        // taken from the scope row states the other two.
        quota("Scopes per IPAM", 5.0)
            .code("L-F493CFD2")
            .describe("The maximum number of scopes you can have per IPAM."),
        quota("Resource discovery associations per IPAM", 5.0).code("L-037D1B6C"),
        quota("IPAMs per Region", 1.0).code("L-F8B4A9E6").fixed(),
    ]
}
