// SPDX-License-Identifier: CC0-1.0

//! The published rows of the EC2 Mac families, read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! An EC2 Mac is a whole Mac computer attached to a Nitro controller, and its only size is
//! `metal`, so the size ladder yields nothing about it: the EBS bandwidth and IOPS the Nitro
//! controller dedicates to it, the Gigabit of its network, how many interfaces it takes and
//! how many addresses each of those takes, the queues one interface is given, the local SSD
//! the newer Macs present to the guest and how many EBS volumes the whole host can hold are
//! FACTS published per Mac host. The vCPUs and the memory of each host are published in
//! [`super::super::MAC_HOSTS`], which the derivation above already reads, so no row restates
//! them.
//!
//! The figures come from the "Amazon EC2 Mac instances" chapter of the EC2 User Guide (the
//! host configurations, their network performance and their local storage), the
//! "Amazon EBS optimized instance types" table (the EBS figures), "Instance volume limits"
//! (the attachment totals) and the "IP addresses per network interface per instance type"
//! table (the interface and address limits).
//!
//! Whether the packets of a session can be copied and whether a local PTP hardware clock is
//! offered are published per HOST rather than once for the family: the Nitro controller the
//! earlier Macs are attached to copies a session's packets and carries no clock, while the one
//! the M3 Ultra and M4 hosts are attached to carries the clock and copies nothing. A Mac runs on
//! a Dedicated Host, which a reboot cannot move the instance off, so no row publishes reboot
//! migration. Each host's processor publishes the frequency AWS states for it, the Apple ones
//! included, and each host's own cores and threads where they are not the one thread per core an
//! Arm architecture gives.

use super::*;

/// The published hardware facts of the EC2 Mac hosts, one row per instance type.
pub(super) static MAC_HOST_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // mac1 — the Intel Mac mini host: an 8th generation Intel Core i7 at a sustained 3.2 GHz.
    // Its Nitro controller dedicates 14,000 Mbps and 80,000 IOPS to EBS — a pre-Nitro-era
    // figure neither the size ladder nor the Apple silicon hosts share — and its EBS volumes
    // are limited to 16 attachments, below what the shared Nitro pool would leave. Its network
    // is the 25 Gigabit of the Mac this host IS, well above the figure every Apple silicon host
    // publishes, its packets can be copied, and its controller carries no local clock. The six
    // cores its twelve vCPUs sit on each run two threads, which an x86 architecture already
    // gives, so no row restates that split.
    PublishedInstanceTypeFacts::of("mac1.metal")
        .ebs(14_000, 80_000, 14_000, 80_000)
        .shared_ebs_attachments(16)
        .network(MAC1_NETWORK_PERFORMANCE)
        .network_bandwidth(MAC1_NETWORK_GBPS, MAC1_NETWORK_GBPS)
        .traffic_mirroring(true)
        .interfaces(MAC_NETWORK_INTERFACES)
        .ipv4_per_interface(MAC_IPV4_ADDRESSES_PER_INTERFACE)
        .ipv4_per_secondary_interface(MAC_IPV4_ADDRESSES_PER_SECONDARY_INTERFACE)
        .host_features(false, false)
        .processor("Intel", 3.2)
        .ena_queues(MAC_ENA_QUEUES_PER_INTERFACE),
    // mac2 — the Apple M1 Mac mini host, whose controller dedicates 10,000 Mbps and 55,000 IOPS
    // to EBS (dedicated rather than burst, a whole host having no larger share to burst into),
    // holds ten EBS volumes attached, and gives each interface 32 ENA queues — the only Mac host
    // whose published count is that one. Its packets can be copied and it carries no local
    // clock, and AWS publishes its eight vCPUs as four cores of two threads each rather than as
    // the one thread per core its architecture would give.
    PublishedInstanceTypeFacts::of("mac2.metal")
        .ebs(MAC_EBS_MBPS, MAC_EBS_IOPS, MAC_EBS_MBPS, MAC_EBS_IOPS)
        .shared_ebs_attachments(MAC_EBS_ATTACHMENTS)
        .threads_per_core(2)
        .network(MAC_NETWORK_PERFORMANCE)
        .network_bandwidth(MAC_NETWORK_GBPS, MAC_NETWORK_GBPS)
        .traffic_mirroring(true)
        .interfaces(MAC_NETWORK_INTERFACES)
        .ipv4_per_interface(MAC_IPV4_ADDRESSES_PER_INTERFACE)
        .ipv4_per_secondary_interface(MAC_IPV4_ADDRESSES_PER_SECONDARY_INTERFACE)
        .host_features(false, false)
        .processor(APPLE_SILICON, M1_SUSTAINED_GHZ)
        .ena_queues(MAC2_METAL_ENA_QUEUES_PER_INTERFACE),
    // mac2-m1ultra — the Apple M1 Ultra host, which publishes the same EBS bandwidth as the M1
    // Mac mini and the queue count every other Mac host publishes.
    PublishedInstanceTypeFacts::of("mac2-m1ultra.metal")
        .ebs(MAC_EBS_MBPS, MAC_EBS_IOPS, MAC_EBS_MBPS, MAC_EBS_IOPS)
        .shared_ebs_attachments(MAC_EBS_ATTACHMENTS)
        .network(MAC_NETWORK_PERFORMANCE)
        .network_bandwidth(MAC_NETWORK_GBPS, MAC_NETWORK_GBPS)
        .traffic_mirroring(true)
        .interfaces(MAC_NETWORK_INTERFACES)
        .ipv4_per_interface(MAC_IPV4_ADDRESSES_PER_INTERFACE)
        .ipv4_per_secondary_interface(MAC_IPV4_ADDRESSES_PER_SECONDARY_INTERFACE)
        .host_features(false, false)
        .processor(APPLE_SILICON, M1_SUSTAINED_GHZ)
        .ena_queues(MAC_ENA_QUEUES_PER_INTERFACE),
    // mac2-m2 — the Apple M2 host, whose controller dedicates the narrower of the two published
    // EBS bandwidths beside the same IOPS.
    PublishedInstanceTypeFacts::of("mac2-m2.metal")
        .ebs(
            MAC_EIGHT_GIGABIT_EBS_MBPS,
            MAC_EBS_IOPS,
            MAC_EIGHT_GIGABIT_EBS_MBPS,
            MAC_EBS_IOPS,
        )
        .shared_ebs_attachments(MAC_EBS_ATTACHMENTS)
        .network(MAC_NETWORK_PERFORMANCE)
        .network_bandwidth(MAC_NETWORK_GBPS, MAC_NETWORK_GBPS)
        .traffic_mirroring(true)
        .interfaces(MAC_NETWORK_INTERFACES)
        .ipv4_per_interface(MAC_IPV4_ADDRESSES_PER_INTERFACE)
        .ipv4_per_secondary_interface(MAC_IPV4_ADDRESSES_PER_SECONDARY_INTERFACE)
        .host_features(false, false)
        .processor(APPLE_SILICON, M2_SUSTAINED_GHZ)
        .ena_queues(MAC_ENA_QUEUES_PER_INTERFACE),
    // mac2-m2pro — the Apple M2 Pro host, which publishes the M2 host's EBS row.
    PublishedInstanceTypeFacts::of("mac2-m2pro.metal")
        .ebs(
            MAC_EIGHT_GIGABIT_EBS_MBPS,
            MAC_EBS_IOPS,
            MAC_EIGHT_GIGABIT_EBS_MBPS,
            MAC_EBS_IOPS,
        )
        .shared_ebs_attachments(MAC_EBS_ATTACHMENTS)
        .network(MAC_NETWORK_PERFORMANCE)
        .network_bandwidth(MAC_NETWORK_GBPS, MAC_NETWORK_GBPS)
        .traffic_mirroring(true)
        .interfaces(MAC_NETWORK_INTERFACES)
        .ipv4_per_interface(MAC_IPV4_ADDRESSES_PER_INTERFACE)
        .ipv4_per_secondary_interface(MAC_IPV4_ADDRESSES_PER_SECONDARY_INTERFACE)
        .host_features(false, false)
        .processor(APPLE_SILICON, M2_SUSTAINED_GHZ)
        .ena_queues(MAC_ENA_QUEUES_PER_INTERFACE),
    // mac-m3ultra — the Apple M3 Ultra host, the first whose controller carries the local PTP
    // hardware clock and copies no session's packets.
    PublishedInstanceTypeFacts::of("mac-m3ultra.metal")
        .ebs(MAC_EBS_MBPS, MAC_EBS_IOPS, MAC_EBS_MBPS, MAC_EBS_IOPS)
        .shared_ebs_attachments(MAC_EBS_ATTACHMENTS)
        .network(MAC_NETWORK_PERFORMANCE)
        .network_bandwidth(MAC_NETWORK_GBPS, MAC_NETWORK_GBPS)
        .traffic_mirroring(false)
        .interfaces(MAC_NETWORK_INTERFACES)
        .ipv4_per_interface(MAC_IPV4_ADDRESSES_PER_INTERFACE)
        .ipv4_per_secondary_interface(MAC_IPV4_ADDRESSES_PER_SECONDARY_INTERFACE)
        .processor(APPLE_SILICON, M3_ULTRA_SUSTAINED_GHZ)
        .host_features(false, true)
        .ena_queues(MAC_ENA_QUEUES_PER_INTERFACE),
    // mac-m4 — the Apple M4 host, which presents its internal 1,900 GB SSD to the guest as a
    // local instance store device and encrypts the traffic between instances in transit. The
    // whole host holds 31 EBS volumes beside that device — more than any other Mac host — and
    // its controller dedicates the narrower published EBS bandwidth to them.
    PublishedInstanceTypeFacts::of("mac-m4.metal")
        .ebs(
            MAC_EIGHT_GIGABIT_EBS_MBPS,
            MAC_EBS_IOPS,
            MAC_EIGHT_GIGABIT_EBS_MBPS,
            MAC_EBS_IOPS,
        )
        .shared_ebs_attachments(MAC_EBS_ATTACHMENTS_WITH_LOCAL_STORE)
        .instance_store(1, MAC_INSTANCE_STORE_GB)
        .network(MAC_NETWORK_PERFORMANCE)
        .network_bandwidth(MAC_NETWORK_GBPS, MAC_NETWORK_GBPS)
        .traffic_mirroring(false)
        .interfaces(MAC_NETWORK_INTERFACES)
        .ipv4_per_interface(MAC_IPV4_ADDRESSES_PER_INTERFACE)
        .ipv4_per_secondary_interface(MAC_IPV4_ADDRESSES_PER_SECONDARY_INTERFACE)
        .host_features(false, true)
        .processor(APPLE_SILICON, MAC_M4_SUSTAINED_GHZ)
        .ena_queues(MAC_ENA_QUEUES_PER_INTERFACE)
        .encryption_in_transit(true),
    // mac-m4pro — the Apple M4 Pro host, with the same local SSD, in-transit encryption, EBS row
    // and published frequency as the M4 one.
    PublishedInstanceTypeFacts::of("mac-m4pro.metal")
        .ebs(
            MAC_EIGHT_GIGABIT_EBS_MBPS,
            MAC_EBS_IOPS,
            MAC_EIGHT_GIGABIT_EBS_MBPS,
            MAC_EBS_IOPS,
        )
        .shared_ebs_attachments(MAC_EBS_ATTACHMENTS_WITH_LOCAL_STORE)
        .instance_store(1, MAC_INSTANCE_STORE_GB)
        .network(MAC_NETWORK_PERFORMANCE)
        .network_bandwidth(MAC_NETWORK_GBPS, MAC_NETWORK_GBPS)
        .traffic_mirroring(false)
        .interfaces(MAC_NETWORK_INTERFACES)
        .ipv4_per_interface(MAC_IPV4_ADDRESSES_PER_INTERFACE)
        .ipv4_per_secondary_interface(MAC_IPV4_ADDRESSES_PER_SECONDARY_INTERFACE)
        .host_features(false, true)
        .processor(APPLE_SILICON, MAC_M4_SUSTAINED_GHZ)
        .ena_queues(MAC_ENA_QUEUES_PER_INTERFACE)
        .encryption_in_transit(true),
    // mac-m4max — the Apple M4 Max host, which presents no local device, holds the ten EBS
    // volumes most Mac hosts do, and publishes the wider EBS bandwidth and the queue count its
    // own row carries.
    PublishedInstanceTypeFacts::of("mac-m4max.metal")
        .ebs(MAC_EBS_MBPS, MAC_EBS_IOPS, MAC_EBS_MBPS, MAC_EBS_IOPS)
        .shared_ebs_attachments(MAC_EBS_ATTACHMENTS)
        .network(MAC_NETWORK_PERFORMANCE)
        .network_bandwidth(MAC_NETWORK_GBPS, MAC_NETWORK_GBPS)
        .traffic_mirroring(false)
        .interfaces(MAC_NETWORK_INTERFACES)
        .ipv4_per_interface(MAC_IPV4_ADDRESSES_PER_INTERFACE)
        .ipv4_per_secondary_interface(MAC_IPV4_ADDRESSES_PER_SECONDARY_INTERFACE)
        .host_features(false, true)
        .processor(APPLE_SILICON, M4_MAX_SUSTAINED_GHZ)
        .ena_queues(MAC_ENA_QUEUES_PER_INTERFACE),
];

/// Who makes the silicon of an Apple silicon Mac host, as `ProcessorInfo$Manufacturer`
/// publishes it.
const APPLE_SILICON: &str = "Apple";

/// The frequency, in GHz, the Apple M1 silicon reaches, as
/// `ProcessorInfo$SustainedClockSpeedInGhz` publishes it for the hosts built on it.
const M1_SUSTAINED_GHZ: f64 = 3.2;

/// The same for the Apple M2 silicon.
const M2_SUSTAINED_GHZ: f64 = 3.5;

/// The same for the Apple M3 Ultra silicon.
const M3_ULTRA_SUSTAINED_GHZ: f64 = 4.0;

/// The same for the hosts built on the Apple M4 and M4 Pro silicon, which publish one figure.
const MAC_M4_SUSTAINED_GHZ: f64 = 3.5;

/// The same for the Apple M4 Max silicon, whose published figure is its own.
const M4_MAX_SUSTAINED_GHZ: f64 = 4.0;

/// The EBS bandwidth, in Mbps, an Apple silicon Mac host's Nitro controller dedicates to it.
///
/// Dedicated rather than burst, so the figure is both the baseline and the maximum of the
/// published row — a whole host has no share of a larger one to burst into.
const MAC_EBS_MBPS: i32 = 10_000;

/// The same figure for the hosts whose published bandwidth is the narrower of the two: 8 Gbps
/// in the Mbps the member reports, dedicated rather than burst like the figure above.
const MAC_EIGHT_GIGABIT_EBS_MBPS: i32 = 8_000;

/// The EBS I/O operations per second that same controller dedicates to it.
const MAC_EBS_IOPS: i32 = 55_000;

/// The EBS volumes an EC2 Mac host holds attached, for the hosts that publish this limit: a
/// figure of the whole host, below what the shared Nitro pool would leave it.
const MAC_EBS_ATTACHMENTS: i32 = 10;

/// "The network performance" of an Apple silicon Mac host, as the published table writes that
/// column.
const MAC_NETWORK_PERFORMANCE: &str = "10 Gigabit";

/// That same figure in Gbps, which is what the host's one network card carries and reaches.
const MAC_NETWORK_GBPS: f64 = 10.0;

/// The same column for the Intel Mac mini host, whose published network is its own and well
/// above every Apple silicon host's.
const MAC1_NETWORK_PERFORMANCE: &str = "25 Gigabit";

/// That figure in Gbps, carried and reached by that host's one network card.
const MAC1_NETWORK_GBPS: f64 = 25.0;

/// The network interfaces one EC2 Mac host takes.
const MAC_NETWORK_INTERFACES: i32 = 8;

/// The private IPv4 addresses each of those interfaces takes.
const MAC_IPV4_ADDRESSES_PER_INTERFACE: i32 = 30;

/// The private IPv4 addresses an interface attached from a secondary network would take: none
/// at all, an EC2 Mac taking no such attachment.
const MAC_IPV4_ADDRESSES_PER_SECONDARY_INTERFACE: i32 = 0;

/// The ENA queues one interface of the Apple M1 Mac mini host is given by default: the count
/// that host alone publishes.
const MAC2_METAL_ENA_QUEUES_PER_INTERFACE: i32 = 32;

/// The ENA queues one interface of every other Mac host is given by default.
const MAC_ENA_QUEUES_PER_INTERFACE: i32 = 8;

/// The local SSD, in GB, an M4 generation Mac host presents to its guest as one device.
const MAC_INSTANCE_STORE_GB: i64 = 1_900;

/// The EBS volumes a Mac host that carries that device can hold attached: the whole host's
/// published total, which its one local device does not come out of.
const MAC_EBS_ATTACHMENTS_WITH_LOCAL_STORE: i32 = 31;
