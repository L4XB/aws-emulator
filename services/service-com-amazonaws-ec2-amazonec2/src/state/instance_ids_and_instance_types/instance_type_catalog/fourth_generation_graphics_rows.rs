// SPDX-License-Identifier: CC0-1.0

//! The published rows of the fourth generation NVIDIA graphics family, read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! What this family publishes that no size multiplier yields: its accelerators
//! (`InstanceTypeInfo$GpuInfo` — the T4 devices it carries, one on every size but the two that
//! hold a quarter of the host's accelerators and the whole of them), the local NVMe device each
//! size carries, the four EBS figures of the size's own row of the published table, the network
//! column of its host, the 2nd generation Intel Xeon Scalable part it runs on and that part's
//! sustained frequency, the ENA queues its adapter gives one interface, and the host features
//! the generation is NOT offered: CloudWatch action based recovery cannot carry the data of a
//! local instance store over, On-Demand hibernation is not offered on an accelerated family at
//! all, the virtual trusted platform module arrived on a later hardware generation, and an
//! instance of the family is not migrated to another host on a user-initiated reboot and carries
//! no local PTP hardware clock. The Elastic Fabric Adapter is offered on no size of it.
//!
//! The figures come from the family's own instance-type specification page (the accelerators,
//! the vCPUs and memory of the bare metal size, the local devices, the network performance and
//! the processor) and the "Amazon EBS optimized instance types" table (the four EBS figures per
//! size): the two sizes below the `4xlarge` publish a baseline they burst above, up to 3,500
//! Mbps and 20,000 IOPS, and the bandwidth is dedicated from that size up, reaching the host's
//! own 19,000 Mbps and 80,000 IOPS on the bare metal size that holds it whole.

use super::*;

/// The `GpuDeviceInfo$Name` of the accelerator this family carries, and its published memory in
/// MiB: a 16 GB device.
const T4_ACCELERATOR: (&str, i32) = ("T4", 16_384);

/// The `GpuDeviceInfo$Manufacturer` of that accelerator.
const NVIDIA: &str = "NVIDIA";

/// The sustained all-core frequency, in GHz, the family's instance-type specification page
/// publishes for the 2nd generation Intel Xeon Scalable (Cascade Lake) part it runs on.
const CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ: f64 = 2.5;

/// The ENA queues each interface of an instance of this family is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the queue count of the adapter the
/// family's network card carries, which every size publishes whatever its own vCPUs.
const T4_ENA_QUEUES_PER_INTERFACE: i32 = 32;

/// The published hardware facts of that family's instance types, one row per type.
pub(super) static FOURTH_GENERATION_GRAPHICS_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("g4dn.xlarge")
        .ebs(950, 3_000, 3_500, 20_000)
        .instance_store(1, 125)
        .network("Up to 25 Gigabit")
        .ena_queues(T4_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .gpus(
            1,
            T4_ACCELERATOR.0,
            NVIDIA,
            T4_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ)
        .auto_recovery(false)
        .nitro_tpm(false)
        .hibernation(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("g4dn.2xlarge")
        .ebs(1_150, 6_000, 3_500, 20_000)
        .instance_store(1, 225)
        .network("Up to 25 Gigabit")
        .ena_queues(T4_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .gpus(
            1,
            T4_ACCELERATOR.0,
            NVIDIA,
            T4_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ)
        .auto_recovery(false)
        .nitro_tpm(false)
        .hibernation(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("g4dn.4xlarge")
        .ebs(4_750, 20_000, 4_750, 20_000)
        .instance_store(1, 225)
        .network("Up to 25 Gigabit")
        .ena_queues(T4_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .gpus(
            1,
            T4_ACCELERATOR.0,
            NVIDIA,
            T4_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ)
        .auto_recovery(false)
        .nitro_tpm(false)
        .hibernation(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("g4dn.8xlarge")
        .ebs(9_500, 40_000, 9_500, 40_000)
        .instance_store(1, 900)
        .network("50 Gigabit")
        .ena_queues(T4_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .gpus(
            1,
            T4_ACCELERATOR.0,
            NVIDIA,
            T4_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ)
        .auto_recovery(false)
        .nitro_tpm(false)
        .hibernation(false)
        .host_features(false, false),
    // The size that holds a quarter of the host's accelerators holds four of its eight devices,
    // the published inventory of this class being read per share of the host rather than per
    // vCPU: the `16xlarge` beside it is twice as wide and carries ONE device.
    PublishedInstanceTypeFacts::of("g4dn.12xlarge")
        .ebs(9_500, 40_000, 9_500, 40_000)
        .instance_store(1, 900)
        .network("50 Gigabit")
        .ena_queues(T4_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .gpus(
            4,
            T4_ACCELERATOR.0,
            NVIDIA,
            T4_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ)
        .auto_recovery(false)
        .nitro_tpm(false)
        .hibernation(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("g4dn.16xlarge")
        .ebs(9_500, 40_000, 9_500, 40_000)
        .instance_store(1, 900)
        .network("50 Gigabit")
        .ena_queues(T4_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .gpus(
            1,
            T4_ACCELERATOR.0,
            NVIDIA,
            T4_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ)
        .auto_recovery(false)
        .nitro_tpm(false)
        .hibernation(false)
        .host_features(false, false),
    // The bare metal size holds the WHOLE host: its vCPUs and memory are the host's own rather
    // than the widest virtualized size's, and it carries that host's eight accelerators and both
    // of its local devices.
    PublishedInstanceTypeFacts::of("g4dn.metal")
        .vcpus(96)
        .memory_gib(384)
        .ebs(19_000, 80_000, 19_000, 80_000)
        .instance_store(2, 900)
        .network("100 Gigabit")
        .ena_queues(T4_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .gpus(
            8,
            T4_ACCELERATOR.0,
            NVIDIA,
            T4_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("Intel", CASCADE_LAKE_GRAPHICS_SUSTAINED_GHZ)
        .auto_recovery(false)
        .nitro_tpm(false)
        .hibernation(false)
        .host_features(false, false),
];
