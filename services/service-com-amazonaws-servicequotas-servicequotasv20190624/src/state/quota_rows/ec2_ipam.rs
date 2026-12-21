// SPDX-License-Identifier: CC0-1.0

//! Amazon VPC IP Address Manager's published default-quota catalog, under the `ec2-ipam`
//! service code.

use super::*;

/// One CONTIGUOUS-BLOCK plane of an address family: how many contiguous blocks of that
/// family may be allocated in the Region.
///
/// Every member of such a row but the family's own name is the same across the class — the
/// count is unitless, the quota is published as adjustable, the name is
/// `Max <family> Contig Blocks` (with the abbreviation AWS words it with, since the name is
/// what a client matching on `QuotaName` finds the quota by) and the sentence is the one
/// this service publishes for the class, which states the family and the Region the blocks
/// are allocated in — so one constructor fills it and the two rows of the class cannot
/// drift apart.
///
/// SOURCE: the recorded default-quota listing of this service code, which states that name
/// and that sentence for the class's IPv4 row, with only the address family differing
/// between the rows of the class — the same way it states the two rows of the block-SIZE
/// class below.
fn contiguous_blocks_plane(code: &str, family: &str, blocks: f64) -> QuotaRow {
    quota(format!("Max {family} Contig Blocks"), blocks)
        .code(code)
        .describe(&format!(
            "The maximum number of {family} contiguous blocks that you can allocate in this \
             region."
        ))
}

/// One contiguous-BLOCK SIZE plane of an address family: the prefix length one allocation
/// of that family may be.
///
/// A SIZE rather than a count, published as NOT adjustable, named
/// `Max <family> Contig Block Size` and described with the sentence this service publishes
/// for the class, which states the size of the blocks of that family and the Region they
/// are allocated in.
///
/// SOURCE: the recorded default-quota listing of this service code, which states that name
/// and that sentence for BOTH rows of the class, differing only in the address family.
fn contiguous_block_size_plane(code: &str, family: &str, prefix_length: f64) -> QuotaRow {
    quota(format!("Max {family} Contig Block Size"), prefix_length)
        .code(code)
        .fixed()
        .describe(&format!(
            "The maximum size of {family} contiguous blocks that you can allocate in this \
             region."
        ))
}

/// One plane of ONE IPAM: how many of a resource a single IPAM may hold.
///
/// The class is published as adjustable and unitless, named `<Resource> per IPAM` as AWS
/// words that resource, and described with the sentence this service publishes for the
/// class — the counted resource, lower-cased as the sentence words it, held per IPAM.
///
/// SOURCE: the recorded default-quota listing of this service code, which states that
/// sentence for the scope plane and for the internet-registry-association plane in exactly
/// this form, with only the counted resource differing between them.
fn per_ipam_plane(code: &str, name: &str, counted: &str, limit: f64) -> QuotaRow {
    quota(name, limit)
        .code(code)
        .describe(&format!(
            "The maximum number of {counted} you can have per IPAM."
        ))
}

/// One plane of ONE REGION: how many of a resource this service admits in a Region at all.
///
/// The class is published as NOT adjustable and unitless, named `<Resource> per Region` as
/// AWS words that resource, and described with the sentence this service publishes for the
/// class — the counted resource, lower-cased as the sentence words it, created per AWS
/// Region.
///
/// SOURCE: the recorded default-quota listing of this service code, which states that
/// sentence for the IPAM plane of a Region in exactly this form, with only the counted
/// resource differing between the rows of the class.
fn per_region_plane(code: &str, name: &str, counted: &str, limit: f64) -> QuotaRow {
    quota(name, limit)
        .code(code)
        .fixed()
        .describe(&format!(
            "The maximum number of {counted} you can create per AWS Region."
        ))
}

/// Amazon VPC IP Address Manager's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `ec2-ipam` service code, which states
/// the `QuotaCode` each quota is published under, the name AWS words it with, the sentence
/// AWS publishes for it where that listing states one, its limit and its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it, with the members that
/// listing states for it; a row whose own published sentence that listing does not state
/// carries the sentence of its own CLASS where this service's sourced rows of that shape
/// agree on one form (the classes above). The other quotas that listing carries — the ones
/// under a code whose published name and limit no source available here states — are left to
/// the default-quota-set gap rather than published under a guessed fact.
pub(in crate::state) fn ec2_ipam_quotas() -> Vec<QuotaRow> {
    vec![
        // The CONTIGUOUS-BLOCK planes of the two address families, the first of them the row
        // this service's listing publishes first: both built by the one class constructor,
        // so the IPv6 plane is published exactly as the IPv4 plane is, with its own code,
        // its own limit and its own family.
        contiguous_blocks_plane("L-E9C7F47C", "IPv4", 2.0),
        contiguous_blocks_plane("L-50203861", "IPv6", 1.0),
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
        // one allocation may be, published as NOT adjustable, both built by the one class
        // constructor.
        contiguous_block_size_plane("L-9661390E", "IPv4", 28.0),
        contiguous_block_size_plane("L-67900804", "IPv6", 52.0),
        // The planes of ONE IPAM: the scopes it admits, the internet registries it may be
        // associated with and the prefix list resolvers it may hold, all three published as
        // adjustable and all three built by the one per-IPAM class constructor — the first
        // two with the sentence the recorded listing states under their codes, which is
        // where that class's form comes from.
        per_ipam_plane("L-F493CFD2", "Scopes per IPAM", "scopes", 5.0),
        per_ipam_plane(
            "L-BB69F419",
            "Internet Registry Associations per IPAM",
            "internet registry associations",
            20.0,
        ),
        per_ipam_plane(
            "L-853116AC",
            "Prefix List Resolvers per IPAM",
            "prefix list resolvers",
            10.0,
        ),
        // The RESOURCE-DISCOVERY planes: the discoveries one IPAM may be associated with,
        // published as adjustable, and the two planes of the Region itself — the IPAMs it
        // admits and the resource discoveries it admits — which AWS publishes as NOT
        // adjustable, both built by the one per-Region class constructor, the first with the
        // sentence the recorded listing states under its code, which is where that class's
        // form comes from.
        quota("Resource discovery associations per IPAM", 5.0)
            .code("L-037D1B6C")
            .describe("The maximum number of resource discoveries you can associate per IPAM."),
        per_region_plane("L-F8B4A9E6", "IPAMs per Region", "IPAMs", 1.0),
        per_region_plane(
            "L-F0D8E837",
            "Resource discoveries per Region",
            "resource discoveries",
            1.0,
        ),
        // The ALLOCATION plane of ONE POOL: how many allocations one IPAM pool may hold,
        // published as adjustable the way this service publishes the other planes counted
        // per pool (the CIDRs above). Its own published sentence is not among the data
        // available here, so the row carries the form this service's sourced per-container
        // rows are worded in — the counted resource held per the container that holds it,
        // as the per-IPAM class above words it — and it is replaced the moment the sentence
        // published under this code can be sourced.
        quota("Allocations per IPAM pool", 550_000.0)
            .code("L-BE3D23C2")
            .describe("The maximum number of allocations you can have per IPAM pool."),
        // The ORGANIZATIONAL-UNIT EXCLUSION plane of ONE resource discovery, published as
        // adjustable, with the sentence the recorded listing states under its own code —
        // worded around the resource discovery the exclusions are added to.
        quota("Organizational unit exclusions per resource discovery", 10.0)
            .code("L-CD416D24")
            .describe(
                "The maximum number of organizational unit exclusions you can add per \
                 resource discovery.",
            ),
    ]
}
