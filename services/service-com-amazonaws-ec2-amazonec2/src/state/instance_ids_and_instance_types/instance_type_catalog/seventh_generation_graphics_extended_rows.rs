// SPDX-License-Identifier: CC0-1.0

//! The published rows of the seventh generation graphics family's `e` variant, read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! The family is the memory-rich variant of the seventh generation graphics family: the same
//! Intel Xeon 6 host, carved the same way and with the same EBS, local-device and network
//! ladders — whose figures the sibling family's rows carry, one host being one published column
//! at each width — and a professional NVIDIA device of 96 GiB in place of the 32 GiB one, which
//! is the fact the `e` names. Its accelerator and that device's memory are what these rows
//! publish beside the ladders: the devices a size holds, the local NVMe device it carries, the
//! four EBS figures of its row, the share of the host's network it carries, the Xeon 6 part and
//! its sustained frequency — the part's cores running ONE thread each, so a size reports its
//! vCPUs as that many cores — and the host features an accelerated type is not offered.
//!
//! The figures come from the family's own instance-type specification page (the accelerator and
//! its memory) and from the rows of the family on the same host for everything one host
//! publishes alike.

use super::*;

/// The `GpuDeviceInfo$Name` of the accelerator this family carries, and its published memory in
/// MiB: a 96 GiB professional device, three times the one the family beside it carries.
const RTX_PRO_SERVER_6000_ACCELERATOR: (&str, i32) = ("RTX PRO Server 6000", 98_304);

/// The `GpuDeviceInfo$Manufacturer` of that accelerator.
const NVIDIA: &str = "NVIDIA";

/// The threads one core of this family's processor runs: the part ships with simultaneous
/// multithreading off, so a size's vCPUs ARE its cores.
const ONE_THREAD_PER_CORE: i32 = 1;

/// The published hardware facts of that family's instance types, one row per type.
pub(super) static SEVENTH_GENERATION_GRAPHICS_EXTENDED_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("g7e.2xlarge")
        .threads_per_core(ONE_THREAD_PER_CORE)
        .ebs(4_000, 16_000, 8_000, 32_000)
        .dedicated_ebs_attachments(32)
        .network("25 Gigabit")
        .network_bandwidth(25.0, 25.0)
        .gpus(
            1,
            RTX_PRO_SERVER_6000_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_SERVER_6000_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g7e.4xlarge")
        .threads_per_core(ONE_THREAD_PER_CORE)
        .ebs(8_000, 32_000, 8_000, 32_000)
        .dedicated_ebs_attachments(32)
        .network("50 Gigabit")
        .network_bandwidth(50.0, 50.0)
        .gpus(
            1,
            RTX_PRO_SERVER_6000_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_SERVER_6000_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g7e.8xlarge")
        .threads_per_core(ONE_THREAD_PER_CORE)
        .ebs(16_000, 64_000, 16_000, 64_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 930)
        .network("100 Gigabit")
        .network_bandwidth(100.0, 100.0)
        .efa(1)
        .gpus(
            1,
            RTX_PRO_SERVER_6000_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_SERVER_6000_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    // The size that holds a quarter of the accelerated host holds four of its eight
    // accelerators, and the family's own 1,900 GB local NVMe device.
    PublishedInstanceTypeFacts::of("g7e.12xlarge")
        .threads_per_core(ONE_THREAD_PER_CORE)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 1_900)
        .network("150 Gigabit")
        .network_bandwidth(150.0, 150.0)
        .efa(1)
        .gpus(
            4,
            RTX_PRO_SERVER_6000_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_SERVER_6000_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .ena_srd(false)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g7e.24xlarge")
        .threads_per_core(ONE_THREAD_PER_CORE)
        .ebs(40_000, 160_000, 40_000, 160_000)
        .dedicated_ebs_attachments(64)
        .instance_store(1, 3_800)
        .network("300 Gigabit")
        .network_bandwidth(300.0, 300.0)
        .efa(1)
        .gpus(
            4,
            RTX_PRO_SERVER_6000_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_SERVER_6000_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        // The sizes that hold half the accelerated host and the whole of it carry enough
        // dedicated network bandwidth for ENA Express, which the narrower sizes do not.
        .ena_srd(true)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g7e.48xlarge")
        .threads_per_core(ONE_THREAD_PER_CORE)
        // The size that holds the whole host takes its cores ALL at once, so the one count it
        // can be configured with is its default.
        .cores_all_at_once()
        .ebs(80_000, 320_000, 80_000, 320_000)
        .dedicated_ebs_attachments(128)
        // The size that holds the WHOLE accelerated host carries that host's two EBS cards,
        // which is what spreads its figures over a card each.
        .ebs_cards(2)
        .instance_store(2, 3_800)
        // The whole host's network, carried on the one card this type publishes.
        .network("600 Gigabit")
        .network_bandwidth(600.0, 600.0)
        .efa(1)
        .gpus(
            8,
            RTX_PRO_SERVER_6000_ACCELERATOR.0,
            NVIDIA,
            RTX_PRO_SERVER_6000_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", XEON6_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .ena_srd(true)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, false)
        .traffic_mirroring(false)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0),
];
