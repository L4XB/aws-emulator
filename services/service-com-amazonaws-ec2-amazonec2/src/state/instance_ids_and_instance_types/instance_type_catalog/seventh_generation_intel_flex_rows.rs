// SPDX-License-Identifier: CC0-1.0

//! The published rows of the seventh generation Intel GENERAL PURPOSE family offered with a
//! flexible share of its host, read through [`super::published_instance_type_facts`] like every
//! other row of the catalog.
//!
//! The family is the M7i hardware ([`super::catalog_rows`]'s `m7i` rows) offered with a
//! FLEXIBLE share of it: the same 4th generation Intel Xeon Scalable (Sapphire Rapids) processor
//! at a sustained 3.2 GHz, publishing the same processor features its full-share sibling does,
//! and the same `dedicated` kind of EBS attachment limit — 32 volumes up to the `12xlarge`, then
//! 48 — so one host, one set of those published figures.
//!
//! What the `flex` changes is what a size is GUARANTEED, exactly as it does on the compute
//! optimized family of the same hardware ([`super::catalog_rows`]'s `c7i-flex` rows): the
//! published EBS baseline is a flat 625 Mbps per `xlarge` of size — half of what the M7i ladder
//! gives the same size from the `xlarge` up, and half of the 625 the line itself carries at
//! `large` rather than half of the 650 M7i publishes for that one irregular row, so the smallest
//! size sustains a figure that is not a whole number of Mbps — while the maximum it bursts to is
//! the M7i row's own. The IOPS beside each baseline is the figure the published table carries at
//! THAT bandwidth whatever size holds it: 2,500 at 312.5 Mbps, 3,600 at 625, then 6,000, 12,000,
//! 20,000, 30,000 and 40,000. The network column is a burst ceiling rather than a dedicated share
//! at every size, so each row reads `Up to` and sustains half the share its full-share sibling of
//! the same size does.
//!
//! Because that share is not a fixed allocation, the family is offered neither a Dedicated Host
//! nor a cluster placement group, and the Nitro features its generation otherwise carries —
//! Nitro Enclaves, ENA Express, a configurable number of ENA queues and interface attachments
//! from a secondary network, of which no private address at all is available — are not offered
//! on it either. On-Demand hibernation IS offered, at every size of the family: the published
//! list of the types offered it names the family whatever memory a size carries.
//!
//! The figures come from the family's own instance-type specification page (vCPUs, memory,
//! network performance), the "Amazon EBS optimized instance types" table (the four EBS figures
//! per size), "Instance volume limits" (the volumes a size holds attached), the published list
//! of the instance types offered On-Demand hibernation, and "Placement groups" (the strategies a
//! type whose share of a host is not a fixed allocation is offered).

use super::*;

/// The published hardware facts of the seventh generation Intel general purpose `flex` family's
/// instance types, one row per type.
pub(super) static SEVENTH_GENERATION_INTEL_FLEX_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("m7i-flex.large")
        .ebs_in_tenth_mbps(3_125, 2_500, FLEX_BURST_TENTH_MBPS, FLEX_BURST_IOPS)
        .dedicated_ebs_attachments(FLEX_EBS_ATTACHMENTS)
        .network(FLEX_BURST_NETWORK_PERFORMANCE)
        // HALF the share of the host its M7i sibling of the same size sustains, the way every
        // other guaranteed figure of this family is half that sibling's: what the `flex` changes
        // is what the size is guaranteed, not the ceiling it can reach.
        .network_bandwidth(0.39, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .ena_queues(FLEX_NARROWEST_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", SAPPHIRE_RAPIDS_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .hibernation(true)
        .nitro_enclaves(false)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("m7i-flex.xlarge")
        .ebs(625, 3_600, FLEX_BURST_MBPS, FLEX_BURST_IOPS)
        .dedicated_ebs_attachments(FLEX_EBS_ATTACHMENTS)
        .network(FLEX_BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(0.781, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .ena_queues(FLEX_SECOND_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", SAPPHIRE_RAPIDS_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .hibernation(true)
        .nitro_enclaves(false)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("m7i-flex.2xlarge")
        .ebs(1_250, 6_000, FLEX_BURST_MBPS, FLEX_BURST_IOPS)
        .dedicated_ebs_attachments(FLEX_EBS_ATTACHMENTS)
        .network(FLEX_BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(1.562, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .ena_queues(FLEX_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", SAPPHIRE_RAPIDS_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .hibernation(true)
        .nitro_enclaves(false)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("m7i-flex.4xlarge")
        .ebs(2_500, 12_000, FLEX_BURST_MBPS, FLEX_BURST_IOPS)
        .dedicated_ebs_attachments(FLEX_EBS_ATTACHMENTS)
        .network(FLEX_BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(3.125, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .ena_queues(FLEX_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", SAPPHIRE_RAPIDS_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .hibernation(true)
        .nitro_enclaves(false)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("m7i-flex.8xlarge")
        .ebs(5_000, 20_000, FLEX_BURST_MBPS, FLEX_BURST_IOPS)
        .dedicated_ebs_attachments(FLEX_EBS_ATTACHMENTS)
        .network(FLEX_BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(6.25, SEVENTH_GENERATION_INTEL_BURST_GBPS)
        .ena_queues(FLEX_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", SAPPHIRE_RAPIDS_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .hibernation(true)
        .nitro_enclaves(false)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    // The two widest sizes burst into the wider ceilings their own rows name, and the widest
    // holds the larger pool of volumes this host publishes from the `16xlarge` up.
    PublishedInstanceTypeFacts::of("m7i-flex.12xlarge")
        .ebs(7_500, 30_000, 15_000, 60_000)
        .dedicated_ebs_attachments(FLEX_EBS_ATTACHMENTS)
        .network("Up to 18.75 Gigabit")
        .network_bandwidth(9.375, 18.75)
        .ena_queues(FLEX_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", SAPPHIRE_RAPIDS_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .hibernation(true)
        .nitro_enclaves(false)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
    PublishedInstanceTypeFacts::of("m7i-flex.16xlarge")
        .ebs(10_000, 40_000, 20_000, 80_000)
        .dedicated_ebs_attachments(FLEX_WIDEST_EBS_ATTACHMENTS)
        .network("Up to 25 Gigabit")
        .network_bandwidth(12.5, 25.0)
        .ena_queues(FLEX_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", SAPPHIRE_RAPIDS_SUSTAINED_GHZ)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .dedicated_hosts(false)
        .hibernation(true)
        .nitro_enclaves(false)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false),
];

/// The EBS bandwidth, in Mbps, the sizes up to the `8xlarge` can REACH: the ceiling the rows of
/// those sizes name, which is their full-share sibling's own figure.
const FLEX_BURST_MBPS: i32 = 10_000;

/// The same ceiling in tenths of an Mbps, for the row whose sustained figure carries a fraction
/// and is written in that unit.
const FLEX_BURST_TENTH_MBPS: i32 = FLEX_BURST_MBPS * 10;

/// And the I/O operations per second they can reach, on the same terms.
const FLEX_BURST_IOPS: i32 = 40_000;

/// "The network performance" the sizes up to the `8xlarge` publish: the ceiling their column
/// reads as `Up to`, whatever share of the host each sustains under it.
const FLEX_BURST_NETWORK_PERFORMANCE: &str = "Up to 12.5 Gigabit";

/// The EBS volumes a size up to the `12xlarge` holds attached, which its volumes' own EBS
/// hardware carries rather than the pool shared with its interfaces.
const FLEX_EBS_ATTACHMENTS: i32 = 32;

/// And the larger pool the widest size of this host publishes.
const FLEX_WIDEST_EBS_ATTACHMENTS: i32 = 48;

/// The sustained all-core frequency, in GHz, of the 4th generation Intel Xeon Scalable (Sapphire
/// Rapids) processor this family shares with its full-share sibling, as the EC2 User Guide's
/// "Instance types" chapter publishes it.
const SAPPHIRE_RAPIDS_SUSTAINED_GHZ: f64 = 3.2;
