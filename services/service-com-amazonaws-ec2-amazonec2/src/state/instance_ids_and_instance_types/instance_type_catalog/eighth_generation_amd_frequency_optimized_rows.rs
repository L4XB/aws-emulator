// SPDX-License-Identifier: CC0-1.0

//! The published rows of the eighth generation AMD general purpose family built for FREQUENCY
//! and for the NETWORK, read through [`super::published_instance_type_facts`] like every other
//! row of the catalog.
//!
//! The `z` capability letter is "high frequency" and the `n` one "network and EBS optimized"
//! (AWS's instance-type naming conventions), so this family is the eighth generation AMD EPYC
//! general purpose host ([`super::amd_epyc_rows`]'s `m8a` rows) on the frequency-optimized part
//! of that processor, with twice the EBS allocation of the plain family and an adapter built for
//! the network. Simultaneous multithreading is DISABLED here as it is on every family of this
//! processor, so each vCPU of a size is a core of its own and the only thread count it publishes
//! is one; the ladder tops out at a 96-vCPU host, whose whole width is the `24xlarge` and the
//! bare metal `metal-24xl`, with the `12xlarge` and `metal-12xl` on half of it.
//!
//! Its EBS figures are that host's rows of "Amazon EBS optimized instance types" with the `n`
//! letter's doubled allocation: a size sustains 625 Mbps and 2,500 IOPS per vCPU all the way up
//! to the 60,000 Mbps and 240,000 IOPS of the whole host, and the sizes below the `6xlarge`
//! burst into the [`FREQUENCY_OPTIMIZED_BURST_MBPS`] and [`FREQUENCY_OPTIMIZED_BURST_IOPS`] the
//! plain family's rows name instead. Those volumes are attached to EBS hardware of the type's
//! own rather than out of the pool shared with its interfaces, so EVERY size reports
//! the `dedicated` kind of limit — a bare metal size included, the kind being a fact of that
//! hardware rather than of the hypervisor such a size has none of — in the steps "Instance volume
//! limits" publishes for the family: 32 volumes up to the `6xlarge`, then 64 and 128, while the
//! half-host bare metal size reports its own 39 and the whole-host one the 79 of a whole host.
//!
//! The network figures are the family's own published "Network performance" column: the host
//! carries [`FREQUENCY_OPTIMIZED_HOST_GBPS`] Gigabit, and from the `6xlarge` up each size SUSTAINS
//! the share of it its vCPUs hold — 50, 100 and the host's whole figure. The narrower sizes burst
//! above a sustained figure of their own, and both figures of such a row are the rungs published
//! for its step rather than figures of this host: the narrowest size sustains
//! [`FREQUENCY_OPTIMIZED_NARROW_BASELINE_GBPS`] and reaches [`FREQUENCY_OPTIMIZED_BURST_GBPS`],
//! each step up doubles the figure the step below it sustains and reaches the next ceiling above
//! it ([`FREQUENCY_OPTIMIZED_WIDE_BURST_GBPS`] and the one after it), and the widest of them
//! sustains the [`FREQUENCY_OPTIMIZED_WIDEST_BASELINE_GBPS`] its vCPUs' share of the host comes to
//! while reaching the figure the first dedicated size sustains — the same ceilings the other
//! network optimized families of this hardware generation publish. Its network and EBS bandwidth
//! is CONFIGURABLE, so every size publishes the weightings a launch may ask for; its connection
//! tracking applies the shorter established-TCP idle timeout this hardware publishes; it takes
//! no interface attachment from a secondary network, so no private address at all is available
//! on one; and the packets of a session cannot be copied under its guest. ENA Express is offered
//! from the first size that holds a dedicated share of the host's network up, the sizes under it
//! carrying less of that network than its transport needs, and the Elastic Fabric Adapter on the
//! sizes that hold the WHOLE host — the half-host sizes publish the plain network interface
//! alone, no adapter being offered for a share of this host.
//!
//! The ENA queue figures are that adapter's published counts: an interface of a size that BURSTS
//! above its share is given a queue for each of the size's vCPUs, up to the
//! [`FREQUENCY_OPTIMIZED_BURST_ENA_QUEUES`] such a size is handed; one of a size whose share of
//! the host is dedicated is given the
//! [`FREQUENCY_OPTIMIZED_SHARED_HOST_ENA_QUEUES`] the adapter hands such a size — the half-host
//! sizes included — and one of a size that holds the whole host the
//! [`FREQUENCY_OPTIMIZED_WHOLE_HOST_ENA_QUEUES`] of a whole host. One card holds four queues per
//! vCPU of the size, which its published interfaces are given together — except on the narrowest
//! size, whose card holds the one queue each of its interfaces is given; one interface may be
//! given up to the power of two its vCPUs reach, capped at the 128 of a whole host; and no size
//! takes an interface beyond the ones it publishes.
//!
//! The interfaces each size attaches and the addresses each of those takes are this family's rows
//! of "IP addresses per network interface per instance type": the narrowest size attaches three,
//! the other sizes that burst above their share attach
//! [`FREQUENCY_OPTIMIZED_BURST_NETWORK_INTERFACES`] of them, and the widest burst size and the
//! sizes with a dedicated share attach the eight and sixteen of their own rows. Its published
//! core counts ("Optimize CPU options") are every count up to the type's own on a size of 48
//! cores or fewer, while the size that holds the whole host's 96 cores holds them in the EIGHT
//! memory domains this host presents a guest and publishes every count up to one domain's cores
//! and the multiples of them above that, and a bare metal size — which IS its host rather than a
//! share of one — takes any count. A bare metal size of an x86 family boots in the legacy BIOS
//! mode alone, is offered CloudWatch action based recovery and a local PTP hardware clock, and the
//! move to another host on a user-initiated reboot needs the hypervisor it has none of.
//!
//! The figures come from the family's own instance-type specification page (vCPUs, memory,
//! network performance, the processor's sustained all-core frequency), the "Amazon EBS optimized
//! instance types" table, "Instance volume limits", "IP addresses per network interface per
//! instance type", "Connection tracking timeouts" and "Boot modes".

use super::*;

/// The published hardware facts of the eighth generation AMD frequency- and network-optimized
/// general purpose family's instance types, one row per type.
pub(super) static EIGHTH_GENERATION_AMD_FREQUENCY_OPTIMIZED_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("m8azn.medium")
        .threads_per_core(1)
        .ebs(
            625,
            2_500,
            FREQUENCY_OPTIMIZED_BURST_MBPS,
            FREQUENCY_OPTIMIZED_BURST_IOPS,
        )
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("Up to 25 Gigabit")
        .network_bandwidth(
            FREQUENCY_OPTIMIZED_NARROW_BASELINE_GBPS,
            FREQUENCY_OPTIMIZED_BURST_GBPS,
        )
        .interfaces(3)
        .ipv4_per_interface(4)
        // The one queue a one-vCPU guest's adapter hands each of its interfaces, and the queues
        // its card holds across the three it attaches.
        .ena_queues(1)
        .ena_queue_limits(3, 1)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(NO_EFA_INTERFACES)
        .processor("AMD", FREQUENCY_OPTIMIZED_TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8azn.large")
        .threads_per_core(1)
        .ebs(
            1_250,
            5_000,
            FREQUENCY_OPTIMIZED_BURST_MBPS,
            FREQUENCY_OPTIMIZED_BURST_IOPS,
        )
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("Up to 30 Gigabit")
        .network_bandwidth(
            FREQUENCY_OPTIMIZED_WIDE_BASELINE_GBPS,
            FREQUENCY_OPTIMIZED_WIDE_BURST_GBPS,
        )
        .interfaces(FREQUENCY_OPTIMIZED_BURST_NETWORK_INTERFACES)
        .ipv4_per_interface(20)
        .ena_queues(2)
        // The eight queues this size's card holds across the interfaces attached to it, as the
        // family's row publishes them, and the two vCPUs of the size as the most one interface may
        // be given.
        .ena_queue_limits(8, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(NO_EFA_INTERFACES)
        .processor("AMD", FREQUENCY_OPTIMIZED_TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        // An enclave is carved out of the instance's own vCPUs, and this hardware is offered one
        // from the `large` up rather than from the four vCPUs such a carve-out otherwise needs.
        .nitro_enclaves(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8azn.xlarge")
        .threads_per_core(1)
        .ebs(
            2_500,
            10_000,
            FREQUENCY_OPTIMIZED_BURST_MBPS,
            FREQUENCY_OPTIMIZED_BURST_IOPS,
        )
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("Up to 40 Gigabit")
        .network_bandwidth(
            FREQUENCY_OPTIMIZED_WIDER_BASELINE_GBPS,
            FREQUENCY_OPTIMIZED_WIDER_BURST_GBPS,
        )
        .interfaces(FREQUENCY_OPTIMIZED_BURST_NETWORK_INTERFACES)
        .ipv4_per_interface(20)
        .ena_queues(4)
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(NO_EFA_INTERFACES)
        .processor("AMD", FREQUENCY_OPTIMIZED_TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8azn.3xlarge")
        .threads_per_core(1)
        .ebs(
            7_500,
            30_000,
            FREQUENCY_OPTIMIZED_BURST_MBPS,
            FREQUENCY_OPTIMIZED_BURST_IOPS,
        )
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("Up to 50 Gigabit")
        .network_bandwidth(
            FREQUENCY_OPTIMIZED_WIDEST_BASELINE_GBPS,
            FREQUENCY_OPTIMIZED_WIDEST_BURST_GBPS,
        )
        .interfaces(8)
        .ipv4_per_interface(40)
        // The widest size that still bursts above its share is handed the four queues per
        // interface this adapter hands a burst size, which is where the per-vCPU count of the
        // narrower ones stops.
        .ena_queues(FREQUENCY_OPTIMIZED_BURST_ENA_QUEUES)
        .ena_queue_limits(48, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(NO_EFA_INTERFACES)
        .processor("AMD", FREQUENCY_OPTIMIZED_TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // The first size with a dedicated share of the host's network, which is where ENA Express is
    // offered from — and the first whose share of the host's EBS allocation reaches the ceiling
    // the narrower sizes burst into, so its sustained figures are the ones it reaches.
    PublishedInstanceTypeFacts::of("m8azn.6xlarge")
        .threads_per_core(1)
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("50 Gigabit")
        .network_bandwidth(50.0, 50.0)
        .interfaces(8)
        .ipv4_per_interface(40)
        .ena_queues(FREQUENCY_OPTIMIZED_SHARED_HOST_ENA_QUEUES)
        .ena_queue_limits(96, 32)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(NO_EFA_INTERFACES)
        .processor("AMD", FREQUENCY_OPTIMIZED_TURIN_SUSTAINED_GHZ)
        .ena_srd(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8azn.12xlarge")
        .threads_per_core(1)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("100 Gigabit")
        .network_bandwidth(100.0, 100.0)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(FREQUENCY_OPTIMIZED_SHARED_HOST_ENA_QUEUES)
        .ena_queue_limits(192, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(NO_EFA_INTERFACES)
        .processor("AMD", FREQUENCY_OPTIMIZED_TURIN_SUSTAINED_GHZ)
        .ena_srd(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8azn.24xlarge")
        .threads_per_core(1)
        .ebs(
            FREQUENCY_OPTIMIZED_HOST_MBPS,
            FREQUENCY_OPTIMIZED_HOST_IOPS,
            FREQUENCY_OPTIMIZED_HOST_MBPS,
            FREQUENCY_OPTIMIZED_HOST_IOPS,
        )
        .dedicated_ebs_attachments(128)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("200 Gigabit")
        .network_bandwidth(
            FREQUENCY_OPTIMIZED_HOST_GBPS,
            FREQUENCY_OPTIMIZED_HOST_GBPS,
        )
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .cores_in_complexes_of(12)
        .ena_queues(FREQUENCY_OPTIMIZED_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(384, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(1)
        .processor("AMD", FREQUENCY_OPTIMIZED_TURIN_SUSTAINED_GHZ)
        .ena_srd(true)
        .host_features(true, false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8azn.metal-12xl")
        .threads_per_core(1)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(39)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("100 Gigabit")
        .network_bandwidth(100.0, 100.0)
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(FREQUENCY_OPTIMIZED_SHARED_HOST_ENA_QUEUES)
        .ena_queue_limits(192, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(NO_EFA_INTERFACES)
        .processor("AMD", FREQUENCY_OPTIMIZED_TURIN_SUSTAINED_GHZ)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8azn.metal-24xl")
        .threads_per_core(1)
        .ebs(
            FREQUENCY_OPTIMIZED_HOST_MBPS,
            FREQUENCY_OPTIMIZED_HOST_IOPS,
            FREQUENCY_OPTIMIZED_HOST_MBPS,
            FREQUENCY_OPTIMIZED_HOST_IOPS,
        )
        // A whole host's volumes are attached to the same EBS hardware of its own that every
        // other size of this host publishes, so its limit is of the `dedicated` kind too.
        .dedicated_ebs_attachments(79)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("200 Gigabit")
        .network_bandwidth(
            FREQUENCY_OPTIMIZED_HOST_GBPS,
            FREQUENCY_OPTIMIZED_HOST_GBPS,
        )
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(FREQUENCY_OPTIMIZED_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(384, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(1)
        .processor("AMD", FREQUENCY_OPTIMIZED_TURIN_SUSTAINED_GHZ)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
];

/// The sustained all-core frequency, in GHz, of the frequency-optimized part of this AMD EPYC
/// generation, as the family's specification page publishes it — the figure
/// `ProcessorInfo$SustainedClockSpeedInGhz` reports at every size of the family, bare metal
/// included.
const FREQUENCY_OPTIMIZED_TURIN_SUSTAINED_GHZ: f64 = 5.0;

/// The bandwidth, in Mbps, the sizes below the family's dedicated share can REACH: the ceiling
/// the rows of those sizes name, which is the plain eighth generation AMD family's own — the
/// ladder this family doubles is the SUSTAINED column, not the one a narrow size bursts into.
const FREQUENCY_OPTIMIZED_BURST_MBPS: i32 = 10_000;

/// And the I/O operations per second they can reach, on the same terms.
const FREQUENCY_OPTIMIZED_BURST_IOPS: i32 = 40_000;

/// The network bandwidth, in Gbps, the NARROWEST size sustains: the first rung of the ladder this
/// family's BURST rows carry. A burst row's sustained figure is the rung published for its step
/// rather than the share of the host its vCPUs hold — which is what the sizes from the first
/// DEDICATED share up carry, out of the host's [`FREQUENCY_OPTIMIZED_HOST_GBPS`].
///
/// The recorded catalog pins that ladder at its top rung
/// ([`FREQUENCY_OPTIMIZED_WIDEST_BASELINE_GBPS`], which IS the widest burst size's share of the
/// host) and pins the ceiling every one of these rows reaches; the three rungs under it are the
/// figures this family's published rows are read as carrying, and a recording of one of those rows
/// is what would confirm them.
const FREQUENCY_OPTIMIZED_NARROW_BASELINE_GBPS: f64 = 2.5;

/// The rung the step above it sustains: twice that figure, as each of these rows doubles.
const FREQUENCY_OPTIMIZED_WIDE_BASELINE_GBPS: f64 = 5.0;

/// And the rung of the step after that.
const FREQUENCY_OPTIMIZED_WIDER_BASELINE_GBPS: f64 = 10.0;

/// The top rung: the sustained figure of the widest size that still bursts, which is the share of
/// the host's network its twelve vCPUs hold — the first rung of the ladder that is a share of this
/// host rather than a figure of the published burst rows.
const FREQUENCY_OPTIMIZED_WIDEST_BASELINE_GBPS: f64 = 25.0;

/// The ENA queues each interface of a BURST size wider than the three narrowest is given by
/// default (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): where the per-vCPU count of those
/// three stops, below the count a size with a dedicated share of the host is handed.
const FREQUENCY_OPTIMIZED_BURST_ENA_QUEUES: i32 = 4;

/// The interfaces a size that bursts above its share attaches, once past the narrowest one: the
/// count the published "IP addresses per network interface per instance type" rows carry at the
/// `large` and the `xlarge`, which is the same at both rather than a step per size — the widest
/// burst size publishes the eight of its own row.
const FREQUENCY_OPTIMIZED_BURST_NETWORK_INTERFACES: i32 = 4;

/// The network bandwidth, in Gbps, the NARROWEST size can reach: the "Up to" ceiling its
/// published "Network performance" column names, above the share of the host it sustains.
const FREQUENCY_OPTIMIZED_BURST_GBPS: f64 = 25.0;

/// The ceiling the step above it names, a size's published "Up to" figure climbing with the
/// share of the host it sustains rather than standing still across the family.
const FREQUENCY_OPTIMIZED_WIDE_BURST_GBPS: f64 = 30.0;

/// The ceiling of the step after that.
const FREQUENCY_OPTIMIZED_WIDER_BURST_GBPS: f64 = 40.0;

/// And the ceiling of the widest size that still bursts: the figure the first size with a
/// DEDICATED share of the host sustains, which is what the size below it reaches.
const FREQUENCY_OPTIMIZED_WIDEST_BURST_GBPS: f64 = 50.0;

/// The sustained EBS bandwidth, in Mbps, of a WHOLE host of this family: 625 Mbps for each of its
/// 96 vCPUs, the share the ladder carries all the way up rather than stopping at a ceiling below
/// it.
const FREQUENCY_OPTIMIZED_HOST_MBPS: i32 = 60_000;

/// And the I/O operations per second it sustains: 2,500 for each of those vCPUs.
const FREQUENCY_OPTIMIZED_HOST_IOPS: i32 = 240_000;

/// The network bandwidth, in Gbps, of that whole host, which the figure the published column of
/// its widest size names: each of its 96 vCPUs carries a share of it, so the half-host sizes
/// publish 100 Gigabit and each narrower size its own share under the ceiling its row names.
const FREQUENCY_OPTIMIZED_HOST_GBPS: f64 = 200.0;

/// The ENA queues each interface of a size that SHARES its host's network is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the queues this adapter hands an
/// interface without being reconfigured, which every one of those sizes is given whatever its
/// vCPUs — the half-host sizes included, a size that holds the whole host being the only one
/// handed the adapter's own count.
const FREQUENCY_OPTIMIZED_SHARED_HOST_ENA_QUEUES: i32 = 8;

/// And the count a size that holds the WHOLE host is given: twice the count a size sharing it is
/// handed, which is what the published rows of this adapter carry for a whole host.
const FREQUENCY_OPTIMIZED_WHOLE_HOST_ENA_QUEUES: i32 = 16;

/// The Elastic Fabric Adapters (`EfaInfo$MaximumEfaInterfaces`) a size that holds less than the
/// whole host is offered: none at all, the adapter being offered on the whole-host sizes alone.
const NO_EFA_INTERFACES: i32 = 0;
