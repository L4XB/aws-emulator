// SPDX-License-Identifier: CC0-1.0

//! The published rows of the fifth generation Intel memory optimized family whose volumes are
//! carried on EBS HARDWARE of its own, read through [`super::published_instance_type_facts`]
//! like every other row of the catalog.
//!
//! The `b` capability letter names a family with the block-storage hardware of its host (AWS's
//! instance-type naming conventions), so this is the fifth generation Intel memory optimized
//! family ([`super::fifth_generation_intel_memory_rows`]) — the same Intel Xeon Platinum
//! (Cascade Lake) server at a sustained 3.1 GHz, the same size ladder and the same memory per
//! vCPU — with EBS performance of its own: up to 60,000 Mbps and 260,000 IOPS, the highest of
//! the R5 ladder, where the plain family reaches 19,000 Mbps and 80,000 IOPS. Nothing about
//! those figures follows from the size multiplier: the slope of the EBS ladder changes at the
//! `4xlarge`, where the share stops bursting and becomes dedicated.
//!
//! What the family publishes beside them: its network column is the R5 host's own — the share a
//! size sustains beside the 10 Gigabit the narrower sizes burst to — and each of its interfaces
//! is given the eight queues its adapter carries, whatever the size's vCPUs. Those extra EBS
//! volumes are still counted against the pool the instance shares between its volumes, its
//! interfaces and its instance store devices, so the limit every virtualized size publishes is
//! the `shared` kind of limit that pool leaves, while the bare metal size carries the larger
//! pool of a whole host. The family is not among the published hibernation prerequisites, so no
//! size of it is offered On-Demand hibernation whatever its memory; CloudWatch action based
//! recovery is offered at every size, the bare metal one included; the packets of a session are
//! copied by the host's own card at every size; and a user-initiated reboot migrates the
//! instance to another host at every size, that move being the HOST's to make on a bare metal
//! size that has no hypervisor. No size of this hardware carries a local PTP hardware clock,
//! and the bare metal size is offered the legacy BIOS boot mode alone.
//!
//! Its published core counts go up in twos from the `2xlarge` — the cores of those sizes sitting
//! on processor sockets that take them a pair at a time — with the largest virtualized size
//! publishing them from a quarter of its own, while the `large` and the `xlarge` publish every
//! count up to their own and the size that holds the whole host takes any count.
//!
//! The figures come from the family's own instance-type specification page (network bandwidth,
//! the ENA queues one interface is given), the "Amazon EBS optimized instance types" table (the
//! four EBS figures per size), "Instance volume limits" (the attachments a size carries), the
//! "CPU cores and threads per CPU core per instance type" table (the core counts a size
//! publishes) and "Boot modes" (the modes a bare metal size of this generation is offered).

use super::*;

/// The published hardware facts of that family's instance types, one row per type.
pub(super) static FIFTH_GENERATION_INTEL_BLOCK_STORAGE_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("r5b.large")
        .ebs(1_250, 5_417, 10_000, 43_333)
        .shared_ebs_attachments(R5B_SHARED_EBS_ATTACHMENTS)
        .network("Up to 10 Gigabit")
        .network_bandwidth(0.75, R5B_BURST_GBPS)
        .ena_queues(R5B_ENA_QUEUES_PER_INTERFACE)
        .interfaces(3)
        .ipv4_per_interface(10)
        .processor("Intel", R5B_SUSTAINED_GHZ)
        .auto_recovery(true)
        .hibernation(false)
        .traffic_mirroring(true)
        .host_features(true, false),
    PublishedInstanceTypeFacts::of("r5b.xlarge")
        .ebs(2_500, 10_833, 10_000, 43_333)
        .shared_ebs_attachments(R5B_SHARED_EBS_ATTACHMENTS)
        .network("Up to 10 Gigabit")
        .network_bandwidth(1.25, R5B_BURST_GBPS)
        .ena_queues(R5B_ENA_QUEUES_PER_INTERFACE)
        .interfaces(4)
        .ipv4_per_interface(15)
        .processor("Intel", R5B_SUSTAINED_GHZ)
        .auto_recovery(true)
        .hibernation(false)
        .traffic_mirroring(true)
        .host_features(true, false),
    PublishedInstanceTypeFacts::of("r5b.2xlarge")
        .cores_in_steps_of(2)
        .ebs(5_000, 21_667, 10_000, 43_333)
        .shared_ebs_attachments(R5B_SHARED_EBS_ATTACHMENTS)
        .network("Up to 10 Gigabit")
        .network_bandwidth(2.5, R5B_BURST_GBPS)
        .ena_queues(R5B_ENA_QUEUES_PER_INTERFACE)
        .interfaces(4)
        .ipv4_per_interface(15)
        .processor("Intel", R5B_SUSTAINED_GHZ)
        .auto_recovery(true)
        .hibernation(false)
        .traffic_mirroring(true)
        .host_features(true, false),
    PublishedInstanceTypeFacts::of("r5b.4xlarge")
        .cores_in_steps_of(2)
        .ebs(10_000, 43_333, 10_000, 43_333)
        .shared_ebs_attachments(R5B_SHARED_EBS_ATTACHMENTS)
        .network("Up to 10 Gigabit")
        .network_bandwidth(5.0, R5B_BURST_GBPS)
        .ena_queues(R5B_ENA_QUEUES_PER_INTERFACE)
        .interfaces(8)
        .ipv4_per_interface(30)
        .processor("Intel", R5B_SUSTAINED_GHZ)
        .auto_recovery(true)
        .hibernation(false)
        .traffic_mirroring(true)
        .host_features(true, false),
    PublishedInstanceTypeFacts::of("r5b.8xlarge")
        .cores_in_steps_of(2)
        .ebs(20_000, 86_667, 20_000, 86_667)
        .shared_ebs_attachments(R5B_SHARED_EBS_ATTACHMENTS)
        .network("10 Gigabit")
        .network_bandwidth(10.0, 10.0)
        .ena_queues(R5B_ENA_QUEUES_PER_INTERFACE)
        .interfaces(8)
        .ipv4_per_interface(30)
        .processor("Intel", R5B_SUSTAINED_GHZ)
        .auto_recovery(true)
        .hibernation(false)
        .traffic_mirroring(true)
        .host_features(true, false),
    PublishedInstanceTypeFacts::of("r5b.12xlarge")
        .cores_in_steps_of(2)
        .ebs(30_000, 130_000, 30_000, 130_000)
        .shared_ebs_attachments(R5B_SHARED_EBS_ATTACHMENTS)
        .network("12 Gigabit")
        .network_bandwidth(12.0, 12.0)
        .ena_queues(R5B_ENA_QUEUES_PER_INTERFACE)
        .interfaces(8)
        .ipv4_per_interface(30)
        .processor("Intel", R5B_SUSTAINED_GHZ)
        .auto_recovery(true)
        .hibernation(false)
        .traffic_mirroring(true)
        .host_features(true, false),
    PublishedInstanceTypeFacts::of("r5b.16xlarge")
        .cores_in_steps_of(2)
        .ebs(40_000, 173_333, 40_000, 173_333)
        .shared_ebs_attachments(R5B_SHARED_EBS_ATTACHMENTS)
        .network("20 Gigabit")
        .network_bandwidth(20.0, 20.0)
        .ena_queues(R5B_ENA_QUEUES_PER_INTERFACE)
        .interfaces(15)
        .ipv4_per_interface(50)
        .processor("Intel", R5B_SUSTAINED_GHZ)
        .auto_recovery(true)
        .hibernation(false)
        .traffic_mirroring(true)
        .host_features(true, false),
    PublishedInstanceTypeFacts::of("r5b.24xlarge")
        // The largest virtualized size publishes its core counts two at a time from the step
        // itself, like every size between the `xlarge` and it — its cores sit on the host's two
        // processor sockets and are taken one per socket, so the smallest configuration it is
        // offered is one pair — while the size that holds the whole host takes any count.
        .cores_in_steps_of(2)
        .ebs(60_000, 260_000, 60_000, 260_000)
        .shared_ebs_attachments(R5B_SHARED_EBS_ATTACHMENTS)
        .network("25 Gigabit")
        .network_bandwidth(25.0, 25.0)
        .ena_queues(R5B_ENA_QUEUES_PER_INTERFACE)
        .interfaces(15)
        .ipv4_per_interface(50)
        .processor("Intel", R5B_SUSTAINED_GHZ)
        .auto_recovery(true)
        .hibernation(false)
        .traffic_mirroring(true)
        .host_features(true, false),
    PublishedInstanceTypeFacts::of("r5b.metal")
        .ebs(60_000, 260_000, 60_000, 260_000)
        // A bare metal instance's volumes come out of the larger attachment pool the whole host
        // carries, and it has no hypervisor passing anything else through to draw on it.
        .ebs_attachments(31)
        .network("25 Gigabit")
        .network_bandwidth(25.0, 25.0)
        .ena_queues(R5B_ENA_QUEUES_PER_INTERFACE)
        .interfaces(15)
        .ipv4_per_interface(50)
        .processor("Intel", R5B_SUSTAINED_GHZ)
        .auto_recovery(true)
        .hibernation(false)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        // The packets of a session are copied by the host's own card, which a bare metal instance
        // still has, and the move to another host on a user-initiated reboot is the HOST's to make
        // rather than the hypervisor's a bare metal instance has none of.
        .traffic_mirroring(true)
        .host_features(true, false),
];

/// The EBS volumes a VIRTUALIZED size of the family can hold attached
/// (`EbsInfo$MaximumEbsAttachments`): what this hardware generation's shared pool leaves once the
/// instance's primary network interface is counted against it, the family's own EBS hardware
/// carrying the volumes without taking them out of that pool's count.
const R5B_SHARED_EBS_ATTACHMENTS: i32 = 27;

/// The network bandwidth, in Gbps, the sizes below a dedicated share of the host can REACH: the
/// "Up to" ceiling their published "Network performance" column names.
const R5B_BURST_GBPS: f64 = 10.0;

/// The ENA queues each interface of one of these instances is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the queue count of the adapter this
/// host's network card carries, which every size of the family publishes whatever its vCPUs —
/// the same count the plain memory optimized family sharing the host publishes.
const R5B_ENA_QUEUES_PER_INTERFACE: i32 = 8;

/// The sustained all-core frequency, in GHz, of the Intel Xeon Platinum (Cascade Lake) processor
/// this family is built on, as its specification page publishes it.
const R5B_SUSTAINED_GHZ: f64 = 3.1;
