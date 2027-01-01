// SPDX-License-Identifier: CC0-1.0

//! The published rows of the AMD EPYC families, read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! A family here is one share of an AMD EPYC host, and two families carved out of ONE host publish
//! one column at each width — the memory per vCPU is what the family letter changes — so the rows
//! of the compute optimized, general purpose and memory optimized shares of a generation carry the
//! same EBS ladder, network column and capability answers size for size.
//!
//! An AMD family differs from the Intel and Graviton families beside it in more than its
//! processor: its EBS figures are its own at every size, the cores of an EPYC are configured
//! TWO at a time (`VCpuInfo$ValidCores` publishes the even counts alone) or all at once on a
//! size above the published ladder's step, and its newer generations ship with simultaneous
//! multithreading disabled, so each of their vCPUs is a core of its own and the only thread
//! count such a type can be configured with is one. None of that
//! follows from a size multiplier, which is why these rows exist.
//!
//! Each family's comment says where its figures come from: the family's own instance-type
//! specification page (vCPUs, memory, network performance), the "Amazon EBS optimized
//! instance types" table (the four EBS figures), "Instance volume limits" (how many volumes a
//! type holds attached and whether that limit is the volumes' own) and the "IP addresses per
//! network interface per instance type" table (the interface and address limits).

use super::*;

/// The published hardware facts of the AMD EPYC families' instance types, one row per type.
pub(super) static AMD_EPYC_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // C8a — compute optimized on a 5th generation AMD EPYC at a sustained 4.5 GHz, with no
    // local instance store. The family ships with simultaneous multithreading DISABLED, so
    // every vCPU of a size is a core of its own and the only thread count it publishes is one.
    // Its network and EBS bandwidth is CONFIGURABLE, so
    // every size publishes the bandwidth weightings a launch may ask for, and its connection
    // tracking applies the shorter established-TCP idle timeout the newest hardware publishes.
    // Its EBS figures are the ladder's rows of "Amazon EBS optimized instance types": the
    // sizes below the `8xlarge` publish a baseline they burst above, up to 10,000 Mbps and
    // 40,000 IOPS, and the bandwidth is dedicated from that size up, reaching the
    // [`TURIN_WHOLE_HOST_EBS_MBPS`] and 240,000 IOPS of a whole host on the `48xlarge` and on
    // the bare metal size of that width, which IS that host. Those volumes are attached to EBS
    // hardware of the type's own rather than out of the pool shared with its interfaces, so
    // the limit EVERY size reports is the EBS devices' own and is of the `dedicated` kind — the
    // kind being a fact of the host's EBS hardware rather than of the hypervisor a bare metal
    // size has none of — 32 volumes up to the `12xlarge`, then 48, 64 and 128 as the size
    // grows, while the half-host bare metal size reports its own 39 and the whole-host one the
    // 79 of a whole host. ENA Express is offered from the `16xlarge`
    // up, the sizes under it carrying less dedicated network bandwidth than its transport
    // needs;
    // it takes no interface attachment from a secondary network (so no private address at all
    // is available on one), the packets of a session cannot be copied under its guest, and the
    // Elastic Fabric Adapter is offered on the size that holds the whole host and on the bare
    // metal size of the same width. A bare metal size of an x86 family boots in the legacy
    // BIOS mode alone.
    //
    // Its "Network performance" column is the family's own: up to 12.5 Gigabit on the three
    // narrowest sizes and up to 15 on the two above them, then the size's dedicated share of
    // its host — 15, 22.5, 30 and 40 Gigabit — and the 75 Gigabit of the whole host on the
    // `48xlarge` and on the bare metal size of that width, each half-host size publishing the
    // 40 it shares with its own bare metal size.
    //
    // The interfaces each size attaches and the addresses each of those takes are this
    // hardware generation's rows of "IP addresses per network interface per instance type",
    // which carry far more addresses than the generations before it: two interfaces of four
    // private addresses on the narrowest size, then three and four interfaces of 20 addresses,
    // four and eight of 40, ten of 40, twelve of 64 and sixteen of 64 — a count the half-host
    // sizes and the bare metal size of that width publish unchanged — up to the
    // [`WHOLE_HOST_NETWORK_INTERFACES`] interfaces of [`WHOLE_HOST_IPV4_PER_INTERFACE`]
    // addresses the size that holds a whole host of this generation takes, which its bare metal
    // size takes as well. Every size carries both columns, the four whose published counts the
    // size ladder happens to reach included, so a row answers for its own type whatever the
    // ladder derives.
    //
    // Its published core counts ("Optimize CPU options") are every count up to the type's own
    // on the sizes up to the `2xlarge`; a wider virtualized size holds its cores in the EIGHT
    // memory domains this host presents a guest, so the counts it publishes are every count up
    // to the cores of one of its own domains and the multiples of them above that
    // ([`PublishedInstanceTypeFacts::cores_in_complexes_of`]), exactly as the generation before
    // it publishes them from the same width up — and the size that holds the WHOLE host, whose
    // domain carries 24 cores, hands a domain's cores out in PAIRS from four
    // ([`PublishedInstanceTypeFacts::cores_in_paired_complexes_of`]), the way every size of this
    // processor whose domain is that wide does — while a bare metal size, which IS its host
    // rather than a share of one, takes any count.
    //
    // The ENA queue figures are this adapter's, published per size beside those counts: an
    // interface is given its own vCPUs' worth of queues by default up to the eight a size that
    // shares the host is handed, the [`WIDEST_VIRTUALIZED_ENA_QUEUES`] from the `12xlarge` up —
    // the bare metal size that holds half the host included, its guest driving that adapter
    // directly — and the whole adapter's [`TURIN_WHOLE_HOST_ENA_QUEUES`] on the two sizes that
    // hold a whole host; one card holds four queues for each of the size's vCPUs, which its
    // published interfaces are given together, up to the
    // [`WHOLE_HOST_ENA_QUEUES_PER_CARD`] of a whole host; one interface may be given up to the
    // power of two its vCPUs reach, capped at the [`WHOLE_HOST_ENA_QUEUES_PER_INTERFACE`] of
    // that card; and no size takes an interface beyond the ones it publishes once those queues
    // are configured. A bare metal size's queue count IS configurable, the guest driving the
    // adapter rather than a hypervisor handing it queues, which is the one answer of this class
    // its missing hypervisor does not change.
    PublishedInstanceTypeFacts::of("c8a.medium")
        .threads_per_core(1)
        .ebs(325, 2_500, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("Up to 12.5 Gigabit")
        .interfaces(2)
        .ipv4_per_interface(4)
        .ena_queue_limits(2, 1)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8a.large")
        .threads_per_core(1)
        .ebs(650, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("Up to 12.5 Gigabit")
        .interfaces(3)
        .ipv4_per_interface(20)
        .ena_queue_limits(6, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .nitro_enclaves(true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8a.xlarge")
        .threads_per_core(1)
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("Up to 12.5 Gigabit")
        .interfaces(4)
        .ipv4_per_interface(20)
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8a.2xlarge")
        .threads_per_core(1)
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("Up to 15 Gigabit")
        .interfaces(4)
        .ipv4_per_interface(40)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8a.4xlarge")
        .threads_per_core(1)
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("Up to 15 Gigabit")
        .interfaces(8)
        .ipv4_per_interface(40)
        .cores_in_complexes_of(2)
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8a.8xlarge")
        .threads_per_core(1)
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("15 Gigabit")
        .interfaces(10)
        .ipv4_per_interface(40)
        .cores_in_complexes_of(4)
        .ena_queue_limits(128, 32)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8a.12xlarge")
        .threads_per_core(1)
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("22.5 Gigabit")
        .interfaces(12)
        .ipv4_per_interface(64)
        .cores_in_complexes_of(6)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .ena_queue_limits(192, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8a.16xlarge")
        .threads_per_core(1)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("30 Gigabit")
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .cores_in_complexes_of(8)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .ena_queue_limits(256, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8a.24xlarge")
        .threads_per_core(1)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("40 Gigabit")
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .cores_in_complexes_of(12)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .ena_queue_limits(384, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8a.48xlarge")
        .threads_per_core(1)
        .ebs(
            TURIN_WHOLE_HOST_EBS_MBPS,
            240_000,
            TURIN_WHOLE_HOST_EBS_MBPS,
            240_000,
        )
        .dedicated_ebs_attachments(128)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("75 Gigabit")
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .cores_in_paired_complexes_of(24)
        .ena_queues(TURIN_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(
            WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8a.metal-24xl")
        .threads_per_core(1)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(39)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("40 Gigabit")
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .ena_queue_limits(384, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("c8a.metal-48xl")
        .threads_per_core(1)
        .ebs(
            TURIN_WHOLE_HOST_EBS_MBPS,
            240_000,
            TURIN_WHOLE_HOST_EBS_MBPS,
            240_000,
        )
        .dedicated_ebs_attachments(79)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("75 Gigabit")
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(TURIN_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(
            WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(1)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // M8a — general purpose on the SAME 5th generation AMD EPYC host the compute optimized
    // family above is carved out of, at the same sustained [`TURIN_SUSTAINED_GHZ`] and with no
    // local instance store, so the two families publish ONE host's figures and this ladder
    // reads them off the same tables: what differs between them is the memory each size
    // carries, which the module above derives from the name. Simultaneous multithreading is
    // DISABLED here too, so every vCPU of a size is a core of its own and the only thread
    // count it publishes is one.
    //
    // Its EBS figures are that host's rows of "Amazon EBS optimized instance types": the sizes
    // below the `8xlarge` publish a baseline they burst above, up to 10,000 Mbps and 40,000
    // IOPS, and the bandwidth is dedicated from that size up — 15,000, 20,000 and 30,000 Mbps
    // at 60,000, 80,000 and 120,000 IOPS — reaching the [`TURIN_WHOLE_HOST_EBS_MBPS`] and
    // 240,000 IOPS of a whole host, which the virtualized size of that width and the bare metal
    // size that IS the host publish alike. Those
    // volumes are attached to EBS hardware of the type's own rather than out of the pool
    // shared with its interfaces, so EVERY size of the host reports the `dedicated` kind of
    // limit — a bare metal size included, the kind being a fact of that hardware rather than of
    // the hypervisor such a size has none of — in the steps "Instance volume limits" publishes
    // for the family: 32 volumes up to the `12xlarge`, then 48, 64 and 128, while the half-host
    // bare metal size reports its own 39 and the whole-host one the 79 of a whole host.
    //
    // Its network and EBS bandwidth is CONFIGURABLE, so every size publishes the bandwidth
    // weightings a launch may ask for, and its connection tracking applies the shorter
    // established-TCP idle timeout this hardware publishes. Its "Network performance" column
    // is the host's own: up to 12.5 Gigabit on the three narrowest sizes and up to 15 on the
    // two above them, then the size's dedicated share of its host — 15, 22.5, 30 and 40
    // Gigabit — and the 75 Gigabit of the whole host on the `48xlarge` and on the bare metal
    // size of that width, each half-host size publishing the 40 it shares with its own bare
    // metal size. ENA Express is offered from the `16xlarge` up and on both bare metal sizes,
    // the sizes under it carrying less dedicated network bandwidth than its transport needs;
    // it takes no interface attachment from a secondary network (so no private address at all
    // is available on one), the packets of a session cannot be copied under its guest, and the
    // Elastic Fabric Adapter is offered on the size that holds the whole host and on the bare
    // metal size of the same width.
    //
    // The number of ENA queues CAN be changed on this generation's adapter, at every width and
    // on a bare metal size as well. The queues one card of a size holds and the most one of its
    // interfaces may be given are that adapter's published counts at each width — 2 queues per
    // card and one per interface on the narrowest size, then 6, 16, 32, 64, 128, 192, 256 and
    // 384 per card at 2, 4, 8, 16, 32, 64, 64 and [`WHOLE_HOST_ENA_QUEUES_PER_INTERFACE`] per
    // interface — up to the [`WHOLE_HOST_ENA_QUEUES_PER_CARD`] of a whole host of this
    // hardware, and no card takes an interface beyond the ones its size publishes
    // ([`NO_ADDITIONAL_FLEXIBLE_INTERFACES`]). Each interface is given the queues the adapter
    // hands it by DEFAULT: a queue per vCPU up to the eight it hands out unreconfigured, which
    // the module above derives, then the [`WIDEST_VIRTUALIZED_ENA_QUEUES`] of the wide sizes
    // and the [`TURIN_WHOLE_HOST_ENA_QUEUES`] of a whole host.
    //
    // The interfaces each size attaches and the addresses each of those takes are this
    // hardware generation's rows of "IP addresses per network interface per instance type":
    // two interfaces of four private addresses on the narrowest size, then three and four
    // interfaces of 20 addresses, four and eight of 40, ten of 40, twelve of 64 and sixteen of
    // [`WHOLE_HOST_IPV4_PER_INTERFACE`] — a count the half-host sizes and the bare metal size
    // of that width publish unchanged — up to the [`WHOLE_HOST_NETWORK_INTERFACES`] interfaces
    // the size that holds a whole host of this generation takes, which its bare metal size
    // takes as well.
    //
    // Its published core counts ("Optimize CPU options") are every count up to the type's own
    // on the sizes up to the `2xlarge`; a wider virtualized size holds its cores in the EIGHT
    // memory domains this host presents a guest, so the counts it publishes are every count up
    // to the cores of one of its own domains and the multiples of them above that
    // ([`PublishedInstanceTypeFacts::cores_in_complexes_of`]), exactly as the compute optimized
    // family on the same host publishes them — the size that holds the WHOLE host handing a
    // domain's 24 cores out in PAIRS from four
    // ([`PublishedInstanceTypeFacts::cores_in_paired_complexes_of`]) — while a bare metal size,
    // which IS its host rather than a share of one, takes any count. A Nitro Enclave is carved
    // out of the instance's own vCPUs, and this hardware is offered one from the `large` up
    // rather than from the four vCPUs such a carve-out otherwise needs.
    //
    // A bare metal size of an x86 family boots in the legacy BIOS mode alone, and is offered
    // CloudWatch action based recovery and a local PTP hardware clock, while the move to
    // another host on a user-initiated reboot needs the hypervisor it has none of.
    PublishedInstanceTypeFacts::of("m8a.medium")
        .threads_per_core(1)
        .ebs(325, 2_500, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("Up to 12.5 Gigabit")
        .interfaces(2)
        .ipv4_per_interface(4)
        .ena_queue_limits(2, 1)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8a.large")
        .threads_per_core(1)
        .ebs(650, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("Up to 12.5 Gigabit")
        .interfaces(3)
        .ipv4_per_interface(20)
        .ena_queue_limits(6, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .nitro_enclaves(true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8a.xlarge")
        .threads_per_core(1)
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("Up to 12.5 Gigabit")
        .interfaces(4)
        .ipv4_per_interface(20)
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8a.2xlarge")
        .threads_per_core(1)
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("Up to 15 Gigabit")
        .interfaces(4)
        .ipv4_per_interface(40)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8a.4xlarge")
        .threads_per_core(1)
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("Up to 15 Gigabit")
        .interfaces(8)
        .ipv4_per_interface(40)
        .cores_in_complexes_of(2)
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8a.8xlarge")
        .threads_per_core(1)
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("15 Gigabit")
        .interfaces(10)
        .ipv4_per_interface(40)
        .cores_in_complexes_of(4)
        .ena_queue_limits(128, 32)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8a.12xlarge")
        .threads_per_core(1)
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("22.5 Gigabit")
        .interfaces(12)
        .ipv4_per_interface(64)
        .cores_in_complexes_of(6)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .ena_queue_limits(192, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8a.16xlarge")
        .threads_per_core(1)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("30 Gigabit")
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .cores_in_complexes_of(8)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .ena_queue_limits(256, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8a.24xlarge")
        .threads_per_core(1)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("40 Gigabit")
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .cores_in_complexes_of(12)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .ena_queue_limits(384, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8a.48xlarge")
        .threads_per_core(1)
        .ebs(
            TURIN_WHOLE_HOST_EBS_MBPS,
            240_000,
            TURIN_WHOLE_HOST_EBS_MBPS,
            240_000,
        )
        .dedicated_ebs_attachments(128)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("75 Gigabit")
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .cores_in_paired_complexes_of(24)
        .ena_queues(TURIN_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(
            WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(1)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .ena_srd(true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8a.metal-24xl")
        .threads_per_core(1)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(39)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("40 Gigabit")
        .interfaces(16)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .ena_queue_limits(384, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("m8a.metal-48xl")
        .threads_per_core(1)
        .ebs(
            TURIN_WHOLE_HOST_EBS_MBPS,
            240_000,
            TURIN_WHOLE_HOST_EBS_MBPS,
            240_000,
        )
        .dedicated_ebs_attachments(79)
        .bandwidth_weightings(CONFIGURABLE_BANDWIDTH_WEIGHTINGS)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .network("75 Gigabit")
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ipv4_per_interface(WHOLE_HOST_IPV4_PER_INTERFACE)
        .ena_queues(TURIN_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(
            WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .flexible_ena_queues(true)
        .efa(1)
        .processor("AMD", TURIN_SUSTAINED_GHZ)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    // C7a — compute optimized on a 4th generation AMD EPYC (9R14, Genoa) at a sustained
    // 3.7 GHz, with no local instance store. The family ships with simultaneous
    // multithreading DISABLED, so every vCPU of a size is a core of its own and the only
    // thread count it publishes is one. It is carved out of the same 192-vCPU host as the
    // seventh generation Intel compute optimized family, so its EBS figures are that host's
    // rows of "Amazon EBS optimized instance types" — the sizes below the `8xlarge` publish a
    // baseline they burst above, up to 10,000 Mbps and 40,000 IOPS, and the bandwidth is
    // dedicated from that size up, reaching 40,000 Mbps and 240,000 IOPS on the sizes that
    // hold the whole host — and its network figures are that host's published ones: up to
    // 12.5 Gigabit below the `8xlarge`, then the size's share of the host's 50. Its EBS
    // volumes are attached to EBS hardware of the type's own rather than out of the pool
    // shared with its interfaces, so every size reports the `dedicated` kind of limit, in the
    // steps "Instance volume limits" publishes for the family rather than with its size: 32
    // volumes up to the `12xlarge`, then 48, 64 and 88, and 128 on the size that holds the
    // whole host, while the bare metal size of the same width reports the 79 its host shares
    // between every device. Its published core counts are every count up to its own on a size
    // of eight cores or fewer; a wider size holds its cores in the EIGHT memory domains this
    // host presents a guest, so the counts it publishes are every count up to the cores of one
    // of its own domains and the multiples of them above that
    // ([`PublishedInstanceTypeFacts::cores_in_complexes_of`]) — while the two widest virtualized
    // sizes hand the cores of one domain out in PAIRS from four, so their published counts are
    // the even ones of a domain and then whole domains
    // ([`PublishedInstanceTypeFacts::cores_in_paired_complexes_of`]), and the bare metal size,
    // which IS the whole host, takes any count. The
    // number of ENA queues cannot be changed on its adapter and it takes no interface
    // attachment from a secondary network, so no private address at all is available on one;
    // ENA Express is offered from the `12xlarge` up and on the bare metal size, the sizes
    // under it carrying less than the family's dedicated network share, and the Elastic Fabric
    // Adapter on the `48xlarge` and on the bare metal size of the same width. The smallest
    // size takes two interfaces of four private addresses each rather than the count its step
    // of the size ladder publishes. The bare metal size is offered CloudWatch action based
    // recovery, reboot migration and a local PTP hardware clock, and boots the legacy BIOS
    // alone: UEFI reaches every x86 size built on the Nitro System EXCEPT a bare metal one,
    // which has no hypervisor to present it.
    PublishedInstanceTypeFacts::of("c7a.medium")
        .threads_per_core(1)
        .ebs(325, 2_500, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        // The share of the host's dedicated 50 Gigabit this size's vCPUs carry, which the `Up
        // to` of its column does not name: the host carries that figure across the 128 vCPUs of
        // the size that holds its whole share, so a size sustains 0.390625 Gigabit per vCPU and
        // the published column truncates it to three decimals.
        .network_bandwidth(0.39, GENOA_COMPUTE_BURST_GBPS)
        .interfaces(2)
        .ipv4_per_interface(4)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7a.large")
        .threads_per_core(1)
        .ebs(650, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.781, GENOA_COMPUTE_BURST_GBPS)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7a.xlarge")
        .threads_per_core(1)
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.562, GENOA_COMPUTE_BURST_GBPS)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7a.2xlarge")
        .threads_per_core(1)
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(3.125, GENOA_COMPUTE_BURST_GBPS)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7a.4xlarge")
        .threads_per_core(1)
        .cores_in_complexes_of(2)
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(6.25, GENOA_COMPUTE_BURST_GBPS)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7a.8xlarge")
        .threads_per_core(1)
        .cores_in_complexes_of(4)
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("12.5 Gigabit")
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7a.12xlarge")
        .threads_per_core(1)
        .cores_in_complexes_of(6)
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .network("18.75 Gigabit")
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7a.16xlarge")
        .threads_per_core(1)
        .cores_in_complexes_of(8)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .network("25 Gigabit")
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7a.24xlarge")
        .threads_per_core(1)
        .cores_in_complexes_of(12)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .network("37.5 Gigabit")
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7a.32xlarge")
        .threads_per_core(1)
        .cores_in_paired_complexes_of(16)
        .ebs(40_000, 160_000, 40_000, 160_000)
        .dedicated_ebs_attachments(88)
        .network("50 Gigabit")
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7a.48xlarge")
        .threads_per_core(1)
        .cores_in_paired_complexes_of(24)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(128)
        .network("50 Gigabit")
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .efa(1)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("c7a.metal-48xl")
        .threads_per_core(1)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(79)
        .network("50 Gigabit")
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .efa(1)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(true)
        .auto_recovery(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(true, true)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // M7a — general purpose on the SAME 4th generation AMD EPYC (9R14, Genoa) host the compute
    // optimized family above is carved out of, at the same sustained 3.7 GHz and with no local
    // instance store, so the two families publish one host's figures and this ladder reads them
    // off the same tables. Simultaneous multithreading is DISABLED here too, so every vCPU of a
    // size is a core of its own and the only thread count it publishes is one.
    //
    // Its EBS figures are that host's rows of "Amazon EBS optimized instance types": the sizes
    // below the `8xlarge` publish a baseline they burst above, up to 10,000 Mbps and 40,000
    // IOPS, and the bandwidth is dedicated from that size up, reaching 40,000 Mbps and 240,000
    // IOPS on the sizes that hold the whole host. Those volumes are attached to EBS hardware of
    // the type's own rather than out of the pool shared with its interfaces, so every size
    // reports the `dedicated` kind of limit, in the steps "Instance volume limits" publishes for
    // the family: 32 volumes up to the `12xlarge`, then 48, 64 and 88, and 128 on the size that
    // holds the whole host, while the bare metal size of the same width reports the 79 its host
    // shares between every device.
    //
    // Its "Network performance" column is the host's published one: up to 12.5 Gigabit below the
    // `8xlarge`, which sustains that figure, and then the size's dedicated share of the host's 50
    // — 18.75, 25, 37.5 and 50 Gigabit — the `48xlarge` and the bare metal size of that width
    // publishing the whole host's 50. Under the `Up to` of a narrow size's column sits that
    // size's own share of the same 50 Gigabit, 0.390625 per vCPU, which the published column
    // truncates to three decimals.
    //
    // Its published core counts are every count up to its own on a size of eight cores or fewer;
    // a wider size holds its cores in the EIGHT memory domains this host presents a guest, so
    // the counts it publishes are every count up to the cores of one of its own domains and the
    // multiples of them above that
    // ([`PublishedInstanceTypeFacts::cores_in_complexes_of`]) — while the two widest virtualized
    // sizes hand the cores of one domain out in PAIRS from four, so their published counts are
    // the even ones of a domain and then whole domains
    // ([`PublishedInstanceTypeFacts::cores_in_paired_complexes_of`]), exactly as the compute
    // optimized family carved out of the same host publishes them, and the bare metal size, which
    // IS the whole host, takes any count. The number of ENA queues cannot be changed on its
    // adapter and it takes no interface attachment from a secondary network, so no private
    // address at all is available on one; ENA Express is offered from the `12xlarge` up and on
    // the bare metal size, the sizes under it carrying less than the family's dedicated network
    // share, and the Elastic Fabric Adapter on the `48xlarge` and on the bare metal size of the
    // same width. The smallest size takes two interfaces of four private addresses each rather
    // than the count its step of the size ladder publishes. The bare metal size is offered
    // CloudWatch action based recovery, reboot migration and a local PTP hardware clock, and
    // boots the legacy BIOS alone.
    PublishedInstanceTypeFacts::of("m7a.medium")
        .threads_per_core(1)
        .ebs(325, 2_500, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.39, GENOA_COMPUTE_BURST_GBPS)
        .interfaces(2)
        .ipv4_per_interface(4)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7a.large")
        .threads_per_core(1)
        .ebs(650, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.781, GENOA_COMPUTE_BURST_GBPS)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7a.xlarge")
        .threads_per_core(1)
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.562, GENOA_COMPUTE_BURST_GBPS)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7a.2xlarge")
        .threads_per_core(1)
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(3.125, GENOA_COMPUTE_BURST_GBPS)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7a.4xlarge")
        .threads_per_core(1)
        .cores_in_complexes_of(2)
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(6.25, GENOA_COMPUTE_BURST_GBPS)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7a.8xlarge")
        .threads_per_core(1)
        .cores_in_complexes_of(4)
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("12.5 Gigabit")
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7a.12xlarge")
        .threads_per_core(1)
        .cores_in_complexes_of(6)
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .network("18.75 Gigabit")
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7a.16xlarge")
        .threads_per_core(1)
        .cores_in_complexes_of(8)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .network("25 Gigabit")
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7a.24xlarge")
        .threads_per_core(1)
        .cores_in_complexes_of(12)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .network("37.5 Gigabit")
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7a.32xlarge")
        .threads_per_core(1)
        .cores_in_paired_complexes_of(16)
        .ebs(40_000, 160_000, 40_000, 160_000)
        .dedicated_ebs_attachments(88)
        .network("50 Gigabit")
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7a.48xlarge")
        .threads_per_core(1)
        .cores_in_paired_complexes_of(24)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(128)
        .network("50 Gigabit")
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .efa(1)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("m7a.metal-48xl")
        .threads_per_core(1)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(79)
        .network("50 Gigabit")
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .efa(1)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(true)
        .auto_recovery(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(true, true)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // R7a — memory optimized on the SAME 4th generation AMD EPYC (9R14, Genoa) host the two
    // families above are carved out of, at the same sustained 3.7 GHz and with no local instance
    // store, so the three publish one host's figures and this ladder reads them off the same
    // tables. Simultaneous multithreading is DISABLED here too, so every vCPU of a size is a core
    // of its own and the only thread count it publishes is one.
    //
    // Its EBS figures are that host's rows of "Amazon EBS optimized instance types": the sizes
    // below the `8xlarge` publish a baseline they burst above, up to 10,000 Mbps and 40,000 IOPS,
    // and the bandwidth is dedicated from that size up, reaching 40,000 Mbps and 240,000 IOPS on
    // the sizes that hold the whole host. Those volumes are attached to EBS hardware of the type's
    // own rather than out of the pool shared with its interfaces, so every size reports the
    // `dedicated` kind of limit, in the steps "Instance volume limits" publishes for the family:
    // 32 volumes up to the `12xlarge`, then 48, 64 and 88, and 128 on the size that holds the
    // whole host, while the bare metal size of the same width reports the 79 its host shares
    // between every device.
    //
    // Its "Network performance" column is the host's published one: up to 12.5 Gigabit below the
    // `8xlarge`, which sustains that figure, and then the size's dedicated share of the host's 50
    // — 18.75, 25, 37.5 and 50 Gigabit — the `48xlarge` and the bare metal size of that width
    // publishing the whole host's 50. Under the `Up to` of a narrow size's column sits that size's
    // own share of the same 50 Gigabit, 0.390625 per vCPU, which the published column truncates to
    // three decimals.
    //
    // Its published core counts are every count up to its own on a size of eight cores or fewer; a
    // wider size holds its cores in the EIGHT memory domains this host presents a guest, so the
    // counts it publishes are every count up to the cores of one of its own domains and the
    // multiples of them above that
    // ([`PublishedInstanceTypeFacts::cores_in_complexes_of`]) — while the two widest virtualized
    // sizes hand the cores of one domain out in PAIRS from four
    // ([`PublishedInstanceTypeFacts::cores_in_paired_complexes_of`]), exactly as the other families
    // carved out of the same host publish them, and the bare metal size, which
    // IS the whole host, takes any count. The number of ENA queues cannot be changed on its
    // adapter and it takes no interface attachment from a secondary network, so no private
    // address at all is available on one; ENA Express is offered from the `12xlarge` up and on the
    // bare metal size, the sizes under it carrying less than the family's dedicated network share,
    // and the Elastic Fabric Adapter on the `48xlarge` and on the bare metal size of the same
    // width. The smallest size takes two interfaces of four private addresses each rather than the
    // count its step of the size ladder publishes. The bare metal size is offered CloudWatch
    // action based recovery, reboot migration and a local PTP hardware clock, and boots the legacy
    // BIOS alone.
    PublishedInstanceTypeFacts::of("r7a.medium")
        .threads_per_core(1)
        .ebs(325, 2_500, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.39, GENOA_COMPUTE_BURST_GBPS)
        .interfaces(2)
        .ipv4_per_interface(4)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7a.large")
        .threads_per_core(1)
        .ebs(650, 3_600, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.781, GENOA_COMPUTE_BURST_GBPS)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7a.xlarge")
        .threads_per_core(1)
        .ebs(1_250, 6_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.562, GENOA_COMPUTE_BURST_GBPS)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7a.2xlarge")
        .threads_per_core(1)
        .ebs(2_500, 12_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(3.125, GENOA_COMPUTE_BURST_GBPS)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7a.4xlarge")
        .threads_per_core(1)
        .cores_in_complexes_of(2)
        .ebs(5_000, 20_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(6.25, GENOA_COMPUTE_BURST_GBPS)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7a.8xlarge")
        .threads_per_core(1)
        .cores_in_complexes_of(4)
        .ebs(10_000, 40_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .network("12.5 Gigabit")
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(false)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7a.12xlarge")
        .threads_per_core(1)
        .cores_in_complexes_of(6)
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .network("18.75 Gigabit")
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7a.16xlarge")
        .threads_per_core(1)
        .cores_in_complexes_of(8)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(48)
        .network("25 Gigabit")
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7a.24xlarge")
        .threads_per_core(1)
        .cores_in_complexes_of(12)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .network("37.5 Gigabit")
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7a.32xlarge")
        .threads_per_core(1)
        .cores_in_paired_complexes_of(16)
        .ebs(40_000, 160_000, 40_000, 160_000)
        .dedicated_ebs_attachments(88)
        .network("50 Gigabit")
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7a.48xlarge")
        .threads_per_core(1)
        .cores_in_paired_complexes_of(24)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(128)
        .network("50 Gigabit")
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .efa(1)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r7a.metal-48xl")
        .threads_per_core(1)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .dedicated_ebs_attachments(79)
        .network("50 Gigabit")
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .efa(1)
        .processor("AMD", GENOA_SUSTAINED_GHZ)
        .ena_srd(true)
        .auto_recovery(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(true, true)
        .flexible_ena_queues(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // R5a — memory optimized on the 1st generation AMD EPYC (7571) at the sustained
    // [`FIRST_EPYC_SUSTAINED_GHZ`] its specification page publishes, with no local instance
    // store. The family's EBS figures are its OWN rather than the R5
    // ladder's: the three sizes below the `4xlarge` publish a baseline they burst above, up to
    // that size's dedicated 2,880 Mbps and 16,000 IOPS, and from it the bandwidth is dedicated
    // per size up to 13,570 Mbps and 60,000 IOPS on the size that holds the whole host — well
    // under the figures the Intel ladder of the same generation reaches. Its EBS volumes come
    // out of the pool shared with its interfaces and publish 27 attachments at every size. The
    // family is NOT offered on a Dedicated Host, while a running instance of it IS moved to
    // another host on a user-initiated reboot, there being no local device whose data such a
    // move would have to carry over. Its
    // network figures are its own published ones rather than a share of the Intel host of the
    // same generation: the four narrowest sizes sustain the ladder's baseline and burst to
    // 10 Gigabit, the `8xlarge` sustains the figure published for it and bursts to that same
    // ceiling, and from the `12xlarge` up the figure is DEDICATED, so each of those sizes
    // reports it as the bandwidth it sustains and the bandwidth it reaches alike.
    // Each of its interfaces is given the eight ENA queues its adapter carries, whatever the
    // size.
    //
    // The core counts each size publishes are the ones its share of that host is offered — the
    // even counts up to the `4xlarge`, then the quarter of its cores each wider size publishes as
    // its smallest configuration, the multiples of that quarter alone at the `12xlarge`, and the
    // counts the whole host's four compute complexes are offered in on the widest size — which is
    // the column the general purpose family on the same hardware publishes at each width, read
    // from the one place it is written ([`FIRST_EPYC_WHOLE_HOST_VALID_CORES`] and the steps
    // beside it) rather than stated again per family.
    PublishedInstanceTypeFacts::of("r5a.large")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(650, 3_600, 2_880, 16_000)
        .ebs_attachments(27)
        .network_bandwidth(0.75, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("r5a.xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(1_085, 6_000, 2_880, 16_000)
        .ebs_attachments(27)
        .network_bandwidth(1.25, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("r5a.2xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(1_580, 8_333, 2_880, 16_000)
        .ebs_attachments(27)
        .network_bandwidth(2.5, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("r5a.4xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(2_880, 16_000, 2_880, 16_000)
        .ebs_attachments(27)
        .network_bandwidth(5.0, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("r5a.8xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .cores_from(FIRST_EPYC_32_VCPU_SMALLEST_CORES)
        .ebs(4_750, 20_000, 4_750, 20_000)
        .ebs_attachments(27)
        .network_bandwidth(7.5, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("r5a.12xlarge")
        .cores_in_steps_of(FIRST_EPYC_48_VCPU_CORE_STEP)
        .ebs(6_780, 30_000, 6_780, 30_000)
        .ebs_attachments(27)
        .network_bandwidth(10.0, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("r5a.16xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .cores_from(FIRST_EPYC_64_VCPU_SMALLEST_CORES)
        .ebs(9_500, 40_000, 9_500, 40_000)
        .ebs_attachments(27)
        .network_bandwidth(12.0, 12.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("r5a.24xlarge")
        .valid_cores(FIRST_EPYC_WHOLE_HOST_VALID_CORES)
        .ebs(13_570, 60_000, 13_570, 60_000)
        .ebs_attachments(27)
        .network_bandwidth(20.0, 20.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    // T3a — burstable performance on the same 1st generation AMD EPYC (7571) at a sustained
    // 2.2 GHz. Its EBS baseline doubles with the credits each size earns up to the `large` and
    // then stops, so the three largest sizes share one row, and every size bursts above that
    // baseline to the family's ceiling — 2,085 Mbps and 11,800 IOPS below the `large`, then
    // 2,780 Mbps and 15,700 IOPS. Its EBS volumes come out of the pool shared with its
    // interfaces and publish 27 attachments at every size, and its hardware carries no local
    // PTP clock — but an instance of it IS carried over to another host on a user-initiated
    // reboot, which its generation alone would not give it. Its whole ladder shares one host's
    // adapter, so every size publishes the same
    // network column, the same ceiling ([`T3A_ADAPTER_PEAK_GBPS`]) over its own step of the
    // published baseline ladder, which doubles from 32 Megabit at the `nano`, and the same
    // [`FIRST_EPYC_ENA_QUEUES_PER_INTERFACE`] queues per interface as every other family on that
    // host. The cores of an
    // EPYC are configured two at a time. The two narrowest sizes carry a published EBS baseline
    // of their own rather than the halving the sizes above them follow, and the `small` takes
    // two interfaces where the ladder's step publishes three; the `large` size takes 12 private
    // addresses per interface rather than the 10 its step of the size ladder publishes.
    PublishedInstanceTypeFacts::of("t3a.nano")
        .cores_in_steps_of(2)
        .ebs(45, 250, 2_085, 11_800)
        .ebs_attachments(27)
        .network(T3A_NETWORK_PERFORMANCE)
        .network_bandwidth(0.032, T3A_ADAPTER_PEAK_GBPS)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .interfaces(2)
        .ipv4_per_interface(2)
        .host_features(true, false)
        .processor("AMD", 2.2),
    PublishedInstanceTypeFacts::of("t3a.micro")
        .cores_in_steps_of(2)
        .ebs(90, 500, 2_085, 11_800)
        .ebs_attachments(27)
        .network(T3A_NETWORK_PERFORMANCE)
        .network_bandwidth(0.064, T3A_ADAPTER_PEAK_GBPS)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .interfaces(2)
        .ipv4_per_interface(2)
        .host_features(true, false)
        .processor("AMD", 2.2),
    PublishedInstanceTypeFacts::of("t3a.small")
        .cores_in_steps_of(2)
        .ebs(175, 1_000, 2_085, 11_800)
        .ebs_attachments(27)
        .network(T3A_NETWORK_PERFORMANCE)
        .network_bandwidth(0.128, T3A_ADAPTER_PEAK_GBPS)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .interfaces(2)
        .ipv4_per_interface(4)
        .host_features(true, false)
        .processor("AMD", 2.2),
    PublishedInstanceTypeFacts::of("t3a.medium")
        .cores_in_steps_of(2)
        .ebs(350, 2_000, 2_085, 11_800)
        .ebs_attachments(27)
        .network(T3A_NETWORK_PERFORMANCE)
        .network_bandwidth(0.256, T3A_ADAPTER_PEAK_GBPS)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .ipv4_per_interface(6)
        .host_features(true, false)
        .processor("AMD", 2.2),
    PublishedInstanceTypeFacts::of("t3a.large")
        .cores_in_steps_of(2)
        .ebs(695, 4_000, 2_780, 15_700)
        .ebs_attachments(27)
        .network(T3A_NETWORK_PERFORMANCE)
        .network_bandwidth(0.512, T3A_ADAPTER_PEAK_GBPS)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .ipv4_per_interface(12)
        .host_features(true, false)
        .processor("AMD", 2.2),
    PublishedInstanceTypeFacts::of("t3a.xlarge")
        .cores_in_steps_of(2)
        .ebs(695, 4_000, 2_780, 15_700)
        .ebs_attachments(27)
        .network(T3A_NETWORK_PERFORMANCE)
        .network_bandwidth(1.024, T3A_ADAPTER_PEAK_GBPS)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .interfaces(4)
        .ipv4_per_interface(15)
        .host_features(true, false)
        .processor("AMD", 2.2),
    PublishedInstanceTypeFacts::of("t3a.2xlarge")
        .cores_in_steps_of(2)
        .ebs(695, 4_000, 2_780, 15_700)
        .ebs_attachments(27)
        .network(T3A_NETWORK_PERFORMANCE)
        .network_bandwidth(2.048, T3A_ADAPTER_PEAK_GBPS)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .interfaces(4)
        .ipv4_per_interface(15)
        .host_features(true, false)
        .processor("AMD", 2.2),
    // R5ad — memory optimized on the same 1st generation AMD EPYC (7571) at the sustained
    // [`FIRST_EPYC_SUSTAINED_GHZ`] its specification page publishes, with local NVMe devices. Its
    // EBS figures are the R5a ladder's, the two families
    // sharing one hardware generation: the three sizes below the `4xlarge` publish a baseline
    // they burst above, up to that size's dedicated 2,880 Mbps and 16,000 IOPS, and from it the
    // bandwidth is dedicated per size up to 13,570 Mbps and 60,000 IOPS on the size that holds
    // the whole host. What the `d` adds is the local store, published per type as a count and a
    // size that follow no ratio — one device up to the `2xlarge`, two from the `4xlarge` and
    // four from the `16xlarge` — and it is counted against the attachment pool its EBS volumes
    // come out of, so the volume limit each size reports is what those devices leave. The
    // family is NOT offered on a Dedicated Host, its hardware generation carries no local PTP
    // clock, and the data on those local devices cannot be carried over to another host, so no
    // size of it is migrated on a user-initiated reboot — which is what the plain family on the
    // same hardware, carrying no such device, IS. Its network figures and its published core
    // counts are that plain family's at each width, the two being carved out of one host, while
    // the sustained frequency is read PER SIZE from the recorded catalog of this family rather
    // than per family: it reports the processor's all-core turbo
    // ([`FIRST_EPYC_SUSTAINED_GHZ`], the figure every size of the families without local devices
    // on this host publishes) at the `8xlarge` and the `16xlarge`, and the processor's base
    // frequency ([`FIRST_EPYC_BASE_GHZ`]) at every other width. The two columns are two published
    // figures of the one processor, and which of them a size carries is a fact of that size.
    PublishedInstanceTypeFacts::of("r5ad.large")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(650, 3_600, 2_880, 16_000)
        .instance_store(1, 75)
        .network_bandwidth(0.75, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_BASE_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("r5ad.xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(1_085, 6_000, 2_880, 16_000)
        .instance_store(1, 150)
        .network_bandwidth(1.25, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_BASE_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("r5ad.2xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(1_580, 8_333, 2_880, 16_000)
        .instance_store(1, 300)
        .network_bandwidth(2.5, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_BASE_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("r5ad.4xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(2_880, 16_000, 2_880, 16_000)
        .instance_store(2, 300)
        .network_bandwidth(5.0, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_BASE_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("r5ad.8xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .cores_from(FIRST_EPYC_32_VCPU_SMALLEST_CORES)
        .ebs(4_750, 20_000, 4_750, 20_000)
        .instance_store(2, 600)
        .network_bandwidth(7.5, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("r5ad.12xlarge")
        .cores_in_steps_of(FIRST_EPYC_48_VCPU_CORE_STEP)
        .ebs(6_780, 30_000, 6_780, 30_000)
        .instance_store(2, 900)
        .network_bandwidth(10.0, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_BASE_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("r5ad.16xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .cores_from(FIRST_EPYC_64_VCPU_SMALLEST_CORES)
        .ebs(9_500, 40_000, 9_500, 40_000)
        .instance_store(4, 600)
        .network_bandwidth(12.0, 12.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("r5ad.24xlarge")
        .valid_cores(FIRST_EPYC_WHOLE_HOST_VALID_CORES)
        .ebs(13_570, 60_000, 13_570, 60_000)
        .instance_store(4, 900)
        .network_bandwidth(20.0, 20.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_BASE_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    // M5a — general purpose on the same 1st generation AMD EPYC (7571) at a sustained 2.5 GHz,
    // with no local instance store. Its EBS figures are the family's own rows of "Amazon EBS
    // optimized instance types": the three sizes below the `4xlarge` publish a baseline they
    // burst above, up to that size's dedicated 2,880 Mbps and 16,000 IOPS, and from it the
    // bandwidth is dedicated per size up to 13,750 Mbps and 60,000 IOPS on the size that holds
    // the whole host — well under the figures the Intel ladder of the same generation reaches,
    // and with the baseline and the maximum EQUAL from the `4xlarge` up. Its EBS volumes come
    // out of the pool shared with its interfaces and publish 27 attachments at every size, and
    // its published network figures are the family's own: the five sizes below the `12xlarge`
    // sustain the ladder's baseline and burst to 10 Gigabit, and from the `12xlarge` up the
    // figure is DEDICATED, so each of those sizes reports it as the bandwidth it sustains and
    // the bandwidth it reaches alike. Each of its interfaces is given the eight ENA queues its
    // adapter carries, whatever the size. The family is NOT offered on a Dedicated Host.
    // The cores of an EPYC are configured two at a time, so the published core counts of a size
    // are the even ones — from two up to the `4xlarge`, then from the quarter of its cores each
    // wider size publishes as its smallest configuration ([`FIRST_EPYC_32_VCPU_SMALLEST_CORES`]
    // at the `8xlarge`, [`FIRST_EPYC_64_VCPU_SMALLEST_CORES`] at the `16xlarge`) — except the
    // `12xlarge`, which publishes the multiples of that quarter alone, and the size that holds
    // the whole host, which publishes the counts its four compute
    // complexes are offered in. The `xlarge`, with two cores, publishes the one count two.
    PublishedInstanceTypeFacts::of("m5a.large")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(650, 3_600, 2_880, 16_000)
        .ebs_attachments(27)
        .network_bandwidth(0.75, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("m5a.xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(1_085, 6_000, 2_880, 16_000)
        .ebs_attachments(27)
        .network_bandwidth(1.25, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("m5a.2xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(1_580, 8_333, 2_880, 16_000)
        .ebs_attachments(27)
        .network_bandwidth(2.5, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("m5a.4xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(2_880, 16_000, 2_880, 16_000)
        .ebs_attachments(27)
        .network_bandwidth(5.0, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("m5a.8xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .cores_from(FIRST_EPYC_32_VCPU_SMALLEST_CORES)
        .ebs(4_750, 20_000, 4_750, 20_000)
        .ebs_attachments(27)
        .network_bandwidth(7.5, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("m5a.12xlarge")
        .cores_in_steps_of(FIRST_EPYC_48_VCPU_CORE_STEP)
        .ebs(6_780, 30_000, 6_780, 30_000)
        .ebs_attachments(27)
        .network_bandwidth(10.0, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("m5a.16xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .cores_from(FIRST_EPYC_64_VCPU_SMALLEST_CORES)
        .ebs(9_500, 40_000, 9_500, 40_000)
        .ebs_attachments(27)
        .network_bandwidth(12.0, 12.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("m5a.24xlarge")
        .valid_cores(FIRST_EPYC_WHOLE_HOST_VALID_CORES)
        .ebs(13_750, 60_000, 13_750, 60_000)
        .ebs_attachments(27)
        .network_bandwidth(20.0, 20.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false),
    // M5ad — general purpose on the same 1st generation AMD EPYC (7571) host, with local NVMe
    // devices: the M5a ladder's four EBS figures, network figures and published core counts at
    // each width, plus the local store the `d` names — published per type as a count and a size
    // that follow no ratio, one device up to the `2xlarge`, two from the `4xlarge` and four from
    // the `16xlarge`, each of the published size of its own row rather than of one spindle per
    // size. Those devices are counted against the attachment pool its EBS volumes come out of, so
    // the volume limit each size reports is the 27 of that pool less the devices it holds.
    //
    // The family is NOT offered on a Dedicated Host, its hardware generation carries no local PTP
    // hardware clock, and the data on those local devices cannot be carried over to another host,
    // so no size of it is migrated on a user-initiated reboot — which is what the plain family on
    // the same hardware, carrying no such device, IS. Its sustained frequency is read PER SIZE
    // from the recorded catalog of this family rather than per family, exactly as the memory
    // optimized family with local devices on this host reports it: the processor's all-core turbo
    // ([`FIRST_EPYC_SUSTAINED_GHZ`]) at the `8xlarge` and the `16xlarge`, and its base frequency
    // ([`FIRST_EPYC_BASE_GHZ`]) at every other width — two published figures of the one
    // processor, which of them a size carries being a fact of that size.
    PublishedInstanceTypeFacts::of("m5ad.large")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(650, 3_600, 2_880, 16_000)
        .instance_store(1, 75)
        .network_bandwidth(0.75, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_BASE_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m5ad.xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(1_085, 6_000, 2_880, 16_000)
        .instance_store(1, 150)
        .network_bandwidth(1.25, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_BASE_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m5ad.2xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(1_580, 8_333, 2_880, 16_000)
        .instance_store(1, 300)
        .network_bandwidth(2.5, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_BASE_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m5ad.4xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .ebs(2_880, 16_000, 2_880, 16_000)
        .instance_store(2, 300)
        .network_bandwidth(5.0, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_BASE_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m5ad.8xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .cores_from(FIRST_EPYC_32_VCPU_SMALLEST_CORES)
        .ebs(4_750, 20_000, 4_750, 20_000)
        .instance_store(2, 600)
        .network_bandwidth(7.5, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m5ad.12xlarge")
        .cores_in_steps_of(FIRST_EPYC_48_VCPU_CORE_STEP)
        .ebs(6_780, 30_000, 6_780, 30_000)
        .instance_store(2, 900)
        .network_bandwidth(10.0, 10.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_BASE_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m5ad.16xlarge")
        .cores_in_steps_of(FIRST_EPYC_CORE_STEP)
        .cores_from(FIRST_EPYC_64_VCPU_SMALLEST_CORES)
        .ebs(9_500, 40_000, 9_500, 40_000)
        .instance_store(4, 600)
        .network_bandwidth(12.0, 12.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m5ad.24xlarge")
        .valid_cores(FIRST_EPYC_WHOLE_HOST_VALID_CORES)
        .ebs(13_750, 60_000, 13_750, 60_000)
        .instance_store(4, 900)
        .network_bandwidth(20.0, 20.0)
        .ena_queues(FIRST_EPYC_ENA_QUEUES_PER_INTERFACE)
        .processor("AMD", FIRST_EPYC_BASE_GHZ)
        .dedicated_hosts(false)
        .host_features(false, false),
    // M6a — general purpose on a 3rd generation AMD EPYC (7R13, Milan) at a sustained 3.6 GHz,
    // with no local instance store, on the same host as the compute optimized family of the
    // same generation: a 50 Gigabit, 192 vCPU host whose EBS rows the two families share. Those
    // rows are the family's own of "Amazon EBS optimized instance types": the four sizes below
    // the `8xlarge` publish a baseline they burst above, up to 10,000 Mbps and 40,000 IOPS, and
    // the bandwidth is dedicated from that size up, reaching 40,000 Mbps on the `32xlarge` —
    // where the host's EBS hardware is already at its figure, so the wider sizes publish it
    // too — while the IOPS keep growing to the 240,000 of the sizes that hold the whole host.
    // The network column is the published one: a quarter of the host bursting to 12.5 Gigabit
    // below the `8xlarge`, then the size's own share of the 50. Its volumes come out of the
    // pool shared with its interfaces, so every virtualized size leaves the limit the
    // derivation above counts, while the bare metal size carries the 31 EBS volumes "Instance
    // volume limits" publishes for a bare metal instance. ENA Express is offered from the
    // `12xlarge` up — the sizes under it carry less dedicated network bandwidth than its
    // transport needs — and on the bare metal size; the Elastic Fabric Adapter only on the
    // largest virtualized size and that bare metal one, which hold the whole host's network
    // share. The published core counts of a size up to the `4xlarge` are every one up to its
    // own and the `8xlarge` publishes the even ones from four, while each size from the
    // `12xlarge` up publishes a list of its own ([`MILAN_24_CORE_VALID_CORES`] and the lists
    // after it) and the bare metal size takes any count.
    // That bare metal size boots the legacy BIOS alone — UEFI reaches every x86 size built on
    // the Nitro System except a bare metal one, which has no hypervisor to present it — is
    // offered CloudWatch action based recovery, which the hypervisor-backed rule would deny it,
    // and is migrated to another host on a user-initiated reboot, the move being the HOST's to
    // make rather than the hypervisor's it has none of.
    PublishedInstanceTypeFacts::of("m6a.large")
        .ebs(650, 3_600, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.781, MILAN_COMPUTE_BURST_GBPS)
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("m6a.xlarge")
        .ebs(1_250, 6_000, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.562, MILAN_COMPUTE_BURST_GBPS)
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("m6a.2xlarge")
        .ebs(2_500, 12_000, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(3.125, MILAN_COMPUTE_BURST_GBPS)
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("m6a.4xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(6.25, MILAN_COMPUTE_BURST_GBPS)
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("m6a.8xlarge")
        .cores_in_steps_of(2)
        .cores_from(4)
        .ebs(10_000, 40_000, 10_000, 40_000)
        .network("12.5 Gigabit")
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("m6a.12xlarge")
        .valid_cores(MILAN_24_CORE_VALID_CORES)
        .ebs(15_000, 60_000, 15_000, 60_000)
        .network("18.75 Gigabit")
        .processor("AMD", MILAN_SUSTAINED_GHZ),
    PublishedInstanceTypeFacts::of("m6a.16xlarge")
        .valid_cores(MILAN_32_CORE_VALID_CORES)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .network("25 Gigabit")
        .processor("AMD", MILAN_SUSTAINED_GHZ),
    PublishedInstanceTypeFacts::of("m6a.24xlarge")
        .valid_cores(MILAN_48_CORE_VALID_CORES)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .network("37.5 Gigabit")
        .processor("AMD", MILAN_SUSTAINED_GHZ),
    PublishedInstanceTypeFacts::of("m6a.32xlarge")
        .valid_cores(MILAN_64_CORE_VALID_CORES)
        .ebs(40_000, 160_000, 40_000, 160_000)
        .network("50 Gigabit")
        .processor("AMD", MILAN_SUSTAINED_GHZ),
    PublishedInstanceTypeFacts::of("m6a.48xlarge")
        .valid_cores(MILAN_96_CORE_VALID_CORES)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .network("50 Gigabit")
        .efa(1)
        .processor("AMD", MILAN_SUSTAINED_GHZ),
    PublishedInstanceTypeFacts::of("m6a.metal")
        .ebs(40_000, 240_000, 40_000, 240_000)
        .ebs_attachments(31)
        .network("50 Gigabit")
        .efa(1)
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(true, false)
        .boot_modes(LEGACY_BIOS_BOOT_MODE),
    // C6a — compute optimized on the same 3rd generation AMD EPYC (7R13, Milan) host as the
    // general purpose family above, at the same sustained 3.6 GHz and with no local instance
    // store. AWS's "Previous generation instances" page lists the family, so no size of it is the
    // latest generation of its family, while a Dedicated Host still runs every one of them — the
    // page's listing and the host's offering being two different facts.
    // Its EBS figures are its own rows of "Amazon EBS optimized instance types": the four
    // sizes below the `8xlarge` publish a baseline they burst above, up to 10,000 Mbps and
    // 40,000 IOPS, and the bandwidth is dedicated from that size up, reaching 40,000 Mbps on the
    // `32xlarge` and 240,000 IOPS on the sizes that hold the whole host.
    //
    // The network figures are the family's published ladder, carried as the pair each row
    // SUSTAINS and can reach: a size below the host's dedicated share sustains its own published
    // figure — a share of the 50 Gigabit host counted off its vCPUs rather than off the widest
    // size — and bursts to the one ceiling its column names, while a size whose column names a
    // sustained figure carries that figure both ways, which the column alone already fixes. Its
    // volumes come out of the attachment pool shared with its interfaces, so the virtualized
    // sizes leave the limit the derivation counts; the bare metal size takes the 31 EBS volumes
    // "Instance volume limits" publishes for a bare metal instance and IS offered CloudWatch
    // action based recovery, which the hypervisor-backed rule would deny it. The Elastic Fabric
    // Adapter is offered on the largest virtualized size and the bare metal one alone, and ENA
    // Express from the `12xlarge` up and on the bare metal size — the sizes under it carry less
    // dedicated network bandwidth than the Scalable Reliable Datagram transport needs.
    //
    // Hibernation is the published prerequisites' own answer at every size: the family is one
    // they name, so each virtualized size whose memory is under their ceiling is offered it and
    // each size above that ceiling is not, which is what the derivation already counts — EXCEPT
    // the `12xlarge`, the one width of the family the prerequisites leave out, which is offered
    // no hibernation although its memory is well under that ceiling. The bare
    // metal size is offered reboot migration, the move being the HOST's to make, and boots the
    // legacy BIOS alone: UEFI reaches every x86 size built on the Nitro System EXCEPT a bare
    // metal one, which has no hypervisor to present it.
    //
    // The core counts a size can be configured with are the host's published column at that
    // width, which is the same column every family on this processor publishes there: the
    // `8xlarge` publishes the even counts from four up to its own sixteen, and each size from the
    // `12xlarge` up publishes the list of its width ([`MILAN_24_CORE_VALID_CORES`] and the lists
    // after it) — no step describes one, which is why each of those rows carries its list whole.
    // The four narrowest sizes and the bare metal one take any count, which the derivation gives.
    PublishedInstanceTypeFacts::of("c6a.large")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(650, 3_600, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.781, MILAN_COMPUTE_BURST_GBPS)
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("c6a.xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(1_250, 6_000, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.562, MILAN_COMPUTE_BURST_GBPS)
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("c6a.2xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(2_500, 12_000, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(3.125, MILAN_COMPUTE_BURST_GBPS)
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("c6a.4xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(5_000, 20_000, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(6.25, MILAN_COMPUTE_BURST_GBPS)
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("c6a.8xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .cores_in_steps_of(2)
        .cores_from(4)
        .ebs(10_000, 40_000, 10_000, 40_000)
        .network("12.5 Gigabit")
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("c6a.12xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .valid_cores(MILAN_24_CORE_VALID_CORES)
        // The one width of the family the hibernation prerequisites leave out, although its
        // memory is well under the ceiling they set.
        .hibernation(false)
        .ebs(15_000, 60_000, 15_000, 60_000)
        .network("18.75 Gigabit")
        .processor("AMD", MILAN_SUSTAINED_GHZ),
    PublishedInstanceTypeFacts::of("c6a.16xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .valid_cores(MILAN_32_CORE_VALID_CORES)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .network("25 Gigabit")
        .processor("AMD", MILAN_SUSTAINED_GHZ),
    PublishedInstanceTypeFacts::of("c6a.24xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .valid_cores(MILAN_48_CORE_VALID_CORES)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .network("37.5 Gigabit")
        .processor("AMD", MILAN_SUSTAINED_GHZ),
    PublishedInstanceTypeFacts::of("c6a.32xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .valid_cores(MILAN_64_CORE_VALID_CORES)
        .ebs(40_000, 160_000, 40_000, 160_000)
        .network("50 Gigabit")
        .processor("AMD", MILAN_SUSTAINED_GHZ),
    PublishedInstanceTypeFacts::of("c6a.48xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .valid_cores(MILAN_96_CORE_VALID_CORES)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .network("50 Gigabit")
        .efa(1)
        .processor("AMD", MILAN_SUSTAINED_GHZ),
    PublishedInstanceTypeFacts::of("c6a.metal")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .ebs_attachments(31)
        .network("50 Gigabit")
        .efa(1)
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(true, false)
        .boot_modes(LEGACY_BIOS_BOOT_MODE),
    // R6a — memory optimized on that same 3rd generation AMD EPYC (7R13, Milan) host as the two
    // families above, at the same sustained 3.6 GHz and with no local instance store: one host,
    // one published column at each width, the memory its `r` names being what the family letter
    // changes. AWS publishes the whole family as a PREVIOUS generation one — a later generation of
    // the same family has taken its place, which is a fact of the family rather than of the
    // generation number its name carries — so every size of it, the bare metal one included,
    // reports that, while the Dedicated Host the family is offered on stays offered: a host runs
    // the previous generation types AWS publishes it for as much as the current ones.
    // So its EBS figures are that host's rows of "Amazon EBS optimized instance types" —
    // the four sizes below the `8xlarge` publishing a baseline they burst above, up to 10,000 Mbps
    // and 40,000 IOPS, then dedicated bandwidth reaching the host's own 40,000 Mbps on the
    // `32xlarge`, above which the IOPS alone keep growing to the 240,000 of the sizes that hold the
    // whole host — and its network column is that host's published ladder: a share counted off the
    // size's vCPUs bursting to 12.5 Gigabit below the `8xlarge`, then the size's dedicated share of
    // the host's 50.
    //
    // Its volumes come out of the pool shared with its interfaces, so every virtualized size leaves
    // the limit the derivation above counts, while the bare metal size carries the 31 EBS volumes
    // "Instance volume limits" publishes for a bare metal instance. ENA Express is offered from the
    // `12xlarge` up — the sizes under it carry less dedicated network bandwidth than its transport
    // needs — and on the bare metal size; the Elastic Fabric Adapter only on the largest
    // virtualized size and that bare metal one, which hold the whole host's network share. The
    // published core counts of a size up to the `4xlarge` are every one up to its own and the
    // `8xlarge` publishes the even ones from four, while each size from the `12xlarge` up publishes
    // the list of its width ([`MILAN_24_CORE_VALID_CORES`] and the lists after it) and the bare
    // metal size takes any count. That bare metal size boots the legacy BIOS alone — UEFI reaches
    // every x86 size built on the Nitro System except a bare metal one, which has no hypervisor to
    // present it — is offered CloudWatch action based recovery, which the hypervisor-backed rule
    // would deny it, and is migrated to another host on a user-initiated reboot, the move being the
    // HOST's to make.
    PublishedInstanceTypeFacts::of("r6a.large")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(650, 3_600, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(0.781, MILAN_COMPUTE_BURST_GBPS)
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("r6a.xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(1_250, 6_000, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(1.562, MILAN_COMPUTE_BURST_GBPS)
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("r6a.2xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(2_500, 12_000, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(3.125, MILAN_COMPUTE_BURST_GBPS)
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("r6a.4xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(5_000, 20_000, 10_000, 40_000)
        .network("Up to 12.5 Gigabit")
        .network_bandwidth(6.25, MILAN_COMPUTE_BURST_GBPS)
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("r6a.8xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .cores_in_steps_of(MILAN_CORE_STEP)
        .cores_from(MILAN_SMALLEST_PAIRED_CORES)
        .ebs(10_000, 40_000, 10_000, 40_000)
        .network("12.5 Gigabit")
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("r6a.12xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .valid_cores(MILAN_24_CORE_VALID_CORES)
        .ebs(15_000, 60_000, 15_000, 60_000)
        .network("18.75 Gigabit")
        .processor("AMD", MILAN_SUSTAINED_GHZ),
    PublishedInstanceTypeFacts::of("r6a.16xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .valid_cores(MILAN_32_CORE_VALID_CORES)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .network("25 Gigabit")
        .processor("AMD", MILAN_SUSTAINED_GHZ),
    PublishedInstanceTypeFacts::of("r6a.24xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .valid_cores(MILAN_48_CORE_VALID_CORES)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .network("37.5 Gigabit")
        .processor("AMD", MILAN_SUSTAINED_GHZ),
    PublishedInstanceTypeFacts::of("r6a.32xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .valid_cores(MILAN_64_CORE_VALID_CORES)
        .ebs(40_000, 160_000, 40_000, 160_000)
        .network("50 Gigabit")
        .processor("AMD", MILAN_SUSTAINED_GHZ),
    PublishedInstanceTypeFacts::of("r6a.48xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .valid_cores(MILAN_96_CORE_VALID_CORES)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .network("50 Gigabit")
        .efa(1)
        .processor("AMD", MILAN_SUSTAINED_GHZ),
    PublishedInstanceTypeFacts::of("r6a.metal")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs(40_000, 240_000, 40_000, 240_000)
        .ebs_attachments(31)
        .network("50 Gigabit")
        .efa(1)
        .processor("AMD", MILAN_SUSTAINED_GHZ)
        .ena_srd(true)
        .auto_recovery(true)
        .host_features(true, false)
        .boot_modes(LEGACY_BIOS_BOOT_MODE),
];

/// The Gigabit a size of the 3rd generation AMD EPYC compute optimized family below its host's
/// dedicated share can REACH: the one ceiling the `Up to` of every such size's published
/// column names, whatever share of the host that size sustains under it.
const MILAN_COMPUTE_BURST_GBPS: f64 = 12.5;

/// The step the published core counts of a 32-vCPU size of the 3rd generation AMD EPYC host go up
/// in ("CPU cores and threads per CPU core per instance type"): the cores of an EPYC are enabled
/// two at a time, so such a size publishes the even counts alone.
const MILAN_CORE_STEP: i32 = 2;

/// And the smallest count that size publishes: its published list starts at two pairs rather than
/// at the step above.
const MILAN_SMALLEST_PAIRED_CORES: i32 = 4;

/// The core counts a 24-core size of the 3rd generation AMD EPYC host publishes
/// (`VCpuInfo$ValidCores`), as the "CPU cores and threads per CPU core per instance type" table
/// carries them: every count up to the cores of ONE of its processor's compute complexes, and
/// then the multiples of a complex up to its own.
///
/// The four lists that follow are the same column at the widths above this one, and none of them
/// is the one a single step describes — a 32-core size enumerates PAIRS up to half its cores and
/// then jumps to all of them, and the pair and the jump both grow with the width — so each width
/// carries the list AWS publishes for it, in the order AWS writes it.
const MILAN_24_CORE_VALID_CORES: &[i32] = &[1, 2, 3, 4, 5, 6, 7, 8, 16, 24];

/// The same column for a 32-core size of that host.
const MILAN_32_CORE_VALID_CORES: &[i32] = &[4, 6, 8, 10, 12, 14, 16, 32];

/// The same column for a 48-core size.
const MILAN_48_CORE_VALID_CORES: &[i32] = &[4, 6, 8, 10, 12, 14, 16, 32, 48];

/// The same column for a 64-core size, the first width whose cores sit on BOTH of the host's
/// processors.
const MILAN_64_CORE_VALID_CORES: &[i32] = &[8, 12, 16, 20, 24, 28, 32, 64];

/// And for the 96-core size that holds every core of both.
///
/// Read by the accelerated families built on the same host
/// ([`super::gpu_rows`]) as well: one processor, one published column.
pub(super) const MILAN_96_CORE_VALID_CORES: &[i32] = &[8, 12, 16, 20, 24, 28, 32, 64, 96];

/// The ENA queues each interface of an instance on the 1st generation AMD EPYC host is given
/// by default (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the queue count of the
/// adapter that host's network card carries, which every size built on it publishes whatever
/// its vCPUs.
const FIRST_EPYC_ENA_QUEUES_PER_INTERFACE: i32 = 8;

/// The sustained all-core frequency, in GHz, the general purpose and memory optimized families
/// on that host publish for its processor, as each family's instance-type specification page
/// states it. (The burstable family on the same processor publishes a lower figure of its own,
/// which its rows below carry.)
const FIRST_EPYC_SUSTAINED_GHZ: f64 = 2.5;

/// The BASE frequency, in GHz, that same specification page publishes for the processor: the
/// figure the sizes of the memory optimized family with local NVMe devices carry where the
/// recorded catalog reports that column rather than the all-core turbo above.
const FIRST_EPYC_BASE_GHZ: f64 = 2.2;

/// The step the published core counts of a size on that host go up in ("CPU cores and threads
/// per CPU core per instance type"): the cores of an EPYC are enabled two at a time, so the
/// counts a size publishes are the even ones.
const FIRST_EPYC_CORE_STEP: i32 = 2;

/// The smallest core count a 32-vCPU size of that host publishes: its published list starts at
/// the quarter of its cores one of the processor's four compute complexes carries rather than at
/// the step above.
const FIRST_EPYC_32_VCPU_SMALLEST_CORES: i32 = 4;

/// The same floor for a 64-vCPU size, whose complexes are twice as wide.
const FIRST_EPYC_64_VCPU_SMALLEST_CORES: i32 = 8;

/// The step a 48-vCPU size of that host publishes its core counts in: the cores of ONE of those
/// complexes, the multiples of which are the whole of its published list.
const FIRST_EPYC_48_VCPU_CORE_STEP: i32 = 6;

/// The core counts a size that holds a WHOLE host of that generation publishes, in the order
/// AWS writes them: one compute complex's cores, the halfway configuration above it, two
/// complexes, three and all four — a list no single step describes, which is why it is carried
/// whole. Every family carved out of the host publishes it at that width.
const FIRST_EPYC_WHOLE_HOST_VALID_CORES: &[i32] = &[12, 18, 24, 36, 48];

/// The Gigabit a size of the 4th generation AMD EPYC compute optimized family below its host's
/// dedicated share can REACH, on the same terms as [`MILAN_COMPUTE_BURST_GBPS`]: the one
/// ceiling the `Up to` of every such size's published column names.
const GENOA_COMPUTE_BURST_GBPS: f64 = 12.5;

/// "The network performance" every size of the AMD burstable family publishes: the sizes share
/// one host's adapter, so the column reads the same at every step of the ladder.
const T3A_NETWORK_PERFORMANCE: &str = "Up to 5 Gigabit";

/// The Gigabit that adapter carries, which is the figure every size of that family can reach:
/// the one ceiling behind the `Up to` of the column above.
const T3A_ADAPTER_PEAK_GBPS: f64 = 5.0;

/// The sustained frequency, in GHz, of the 3rd generation AMD EPYC host: the all-core turbo
/// its specification page publishes, which is what `ProcessorInfo$SustainedClockSpeedInGhz`
/// reports for every size built on it.
const MILAN_SUSTAINED_GHZ: f64 = 3.6;

/// The sustained frequency, in GHz, of the 5th generation AMD EPYC host: the all-core turbo
/// frequency the specification pages of the compute optimized and general purpose families
/// carved out of it publish, read from one place because it is ONE host's figure rather than
/// one fact per family.
const TURIN_SUSTAINED_GHZ: f64 = 4.5;

/// The ENA queues each interface of a size that holds a WHOLE host of that generation is given
/// by default: the count its adapter hands an interface once the host is not shared, which is
/// twice the [`WIDEST_VIRTUALIZED_ENA_QUEUES`] of the sizes that share one.
const TURIN_WHOLE_HOST_ENA_QUEUES: i32 = 32;

/// The EBS bandwidth, in Mbps, a WHOLE host of that generation carries, which the size that
/// holds all of it both sustains and reaches: the top rung of the family's published "Amazon EBS
/// optimized instance types" ladder, reported for the virtualized size of that width and for the
/// bare metal size that IS the host alike.
///
/// Both of that width's columns name this one figure. The recorded catalog of the compute
/// optimized family shows the whole-host size's MAXIMUM column diverging from the 40,000 its EBS
/// card was taken to reach, and the bare metal size of the same width diverging in both columns
/// while its IOPS pair matches — which is the host's own sustained figure in both, the bare metal
/// size being that host rather than a share of it.
const TURIN_WHOLE_HOST_EBS_MBPS: i32 = 60_000;

/// The sustained frequency, in GHz, of the 4th generation AMD EPYC host, on the same terms as
/// [`MILAN_SUSTAINED_GHZ`]: the all-core turbo its specification page publishes.
const GENOA_SUSTAINED_GHZ: f64 = 3.7;
