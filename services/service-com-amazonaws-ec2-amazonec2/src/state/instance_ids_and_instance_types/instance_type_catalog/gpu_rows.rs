// SPDX-License-Identifier: CC0-1.0

//! The published rows of the accelerated families whose accelerators are GPUs, read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! What a GPU family publishes that no size multiplier yields: the accelerators themselves
//! (`InstanceTypeInfo$GpuInfo` — how many devices, which device and how much memory each
//! carries), the local NVMe devices the family ships with, and the host features an
//! accelerated type is NOT offered — CloudWatch action based recovery cannot carry the data of
//! a local instance store over, and the family is not offered on a Dedicated Host.
//!
//! The figures come from the family's own instance-type specification page (accelerators,
//! vCPUs, memory, local devices, network performance), the "Amazon EBS optimized instance
//! types" table (the four EBS figures) and "Instance volume limits" (how many volumes a type
//! holds attached and whether that limit is the volumes' own).

use super::*;
// The core counts the 3rd generation AMD EPYC host publishes for a size that holds all 96 of its
// cores, read from the rows of the general purpose families on the same processor: one processor,
// one published column, rather than the same list written twice.
use super::amd_epyc_rows::MILAN_96_CORE_VALID_CORES;

/// The ENA queues each interface of a whole-host accelerated instance is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the full queue count of the adapter one
/// of its network cards carries, which is what a guest holding whole cards is handed.
const ACCELERATED_WHOLE_CARD_ENA_QUEUES_PER_INTERFACE: i32 = 32;

/// And the count each interface of an instance holding HALF such a card is given: half that
/// adapter's queues, the step of the published ladder that share of the card carries.
const ACCELERATED_HALF_CARD_ENA_QUEUES_PER_INTERFACE: i32 = 16;

/// The step the published core counts of the sixth generation graphics family's half-host size
/// go up in (`VCpuInfo$ValidCores`): the cores of that size are enabled a slice of the host's
/// processor at a time, so the counts it publishes are the multiples of that slice.
const G6_HALF_HOST_CORE_STEP: i32 = 6;

/// The `GpuDeviceInfo$GpuPartitionSize` of a size that holds HALF of one accelerator, and the
/// memory of that half of the L4 device below: a fraction of a device carries that fraction of
/// its memory.
const HALF_GPU_PARTITION: f64 = 0.5;

/// A QUARTER of one accelerator, on the same terms.
const QUARTER_GPU_PARTITION: f64 = 0.25;

/// And an EIGHTH, the finest fraction the device is carved into.
const EIGHTH_GPU_PARTITION: f64 = 0.125;

/// The memory, in MiB, of half of the L4 device [`L4_ACCELERATOR`] names.
const HALF_L4_MEMORY_MIB: i32 = L4_ACCELERATOR.1 / 2;

/// Of a quarter of it.
const QUARTER_L4_MEMORY_MIB: i32 = L4_ACCELERATOR.1 / 4;

/// And of an eighth of it.
const EIGHTH_L4_MEMORY_MIB: i32 = L4_ACCELERATOR.1 / 8;

/// The `GpuDeviceInfo$Name` of the accelerator the sixth generation graphics families carry,
/// and its published memory in MiB: a 24 GB device.
const L4_ACCELERATOR: (&str, i32) = ("L4", 22_888);

/// The accelerator the sixth generation graphics family's `e` variant carries, and its
/// published memory in MiB: a 48 GB device, twice the one above.
const L40S_ACCELERATOR: (&str, i32) = ("L40S", 45_776);

/// The ENA queues each interface of the sixth generation graphics family's `e` variant is given
/// by default (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`) on a size that holds WHOLE
/// network cards of its host: the full queue count of the adapter one of those cards carries.
const L40S_ENA_QUEUES_PER_INTERFACE: i32 = 32;

/// And the count a size that holds a SHARE of one such card publishes: half that adapter's
/// queues, which is what its share of the card is given.
const L40S_SHARED_CARD_ENA_QUEUES_PER_INTERFACE: i32 = 16;

/// The network interfaces ONE network card of that family takes, as the published "IP addresses
/// per network interface per instance type" table carries them: the sizes that hold several of
/// the host's cards take that many times this count together, which is the limit the INSTANCE
/// publishes.
const L40S_INTERFACES_PER_CARD: i32 = 10;

/// The accelerator the fifth generation x86 graphics family carries, and its published memory
/// in MiB: the same 24 GB of the device above, this one the generation before it.
const A10G_ACCELERATOR: (&str, i32) = ("A10G", 22_888);

/// The accelerator the AWS Graviton graphics family carries, and its published memory in MiB:
/// a 16 GB device.
const T4G_ACCELERATOR: (&str, i32) = ("T4g", 16_384);

/// The ENA queues each interface of the fifth generation x86 graphics family is given by
/// default (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the full queue count of the
/// adapter that family's network card carries, published by every size from the `4xlarge` up
/// whatever its own vCPUs.
const A10G_ENA_QUEUES_PER_INTERFACE: i32 = 32;

/// And the count the two narrowest sizes of it publish: the queues that adapter hands an
/// interface of a size that holds this little of the host.
const A10G_NARROW_ENA_QUEUES_PER_INTERFACE: i32 = 8;

/// And the count the AWS Graviton graphics family's own adapter hands an interface, on the same
/// terms.
const T4G_ENA_QUEUES_PER_INTERFACE: i32 = 8;

/// The Amazon EBS volumes the size that holds the WHOLE fifth generation x86 graphics host
/// holds attached, as "Instance volume limits" publishes it for that one type.
const A10G_WHOLE_HOST_EBS_ATTACHMENTS: i32 = 9;

/// The `GpuDeviceInfo$Manufacturer` of every accelerator here.
const NVIDIA: &str = "NVIDIA";

/// The ENA queues each interface of a memory-rich graphics instance is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the queue count of the adapter that
/// family's network card carries, which both of its sizes publish whatever their vCPUs.
const GR6_ENA_QUEUES_PER_INTERFACE: i32 = 8;

/// The published hardware facts of the GPU families' instance types, one row per type.
pub(super) static GPU_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // Gr6 — the graphics family's memory-rich pair, 3rd generation AMD EPYC at a sustained
    // 3.4 GHz with ONE L4 accelerator whatever the size, 8 GiB of system memory per vCPU and
    // local NVMe devices whose count and size are the type's own: one 600 GB device on the
    // `4xlarge` and two 450 GB ones on the `8xlarge`. Its EBS volumes are attached to EBS
    // hardware of the type's own rather than out of the pool shared with its interfaces, so
    // the 32 attachments each size reports are the volumes' own; the `4xlarge` publishes
    // 8,000 Mbps and 32,000 IOPS and the `8xlarge` twice that. Neither size is offered on a
    // Dedicated Host, ENA Express is not offered on the family, and the Elastic Fabric Adapter
    // is offered on the larger size alone, which also has the whole 25 Gigabit of its share of
    // the host's network rather than bursting up to it. The smaller size sustains 10 Gbps of
    // that 25 — the figure published for it, which is neither its share of the host nor the
    // ceiling it bursts to — and each interface of either size is given the eight ENA queues
    // the family's adapter carries. Its accelerator is published for graphics work beside
    // machine learning, neither
    // size is migrated to another host on a user-initiated reboot and neither carries a local
    // clock, and neither takes an interface attachment from a secondary network, so each
    // publishes none of the addresses such an interface would take. The cores of the larger
    // size sit on BOTH of the host's processor sockets and are taken one per socket, so it
    // publishes the even counts alone where the smaller size publishes every count.
    PublishedInstanceTypeFacts::of("gr6.4xlarge")
        .ebs(8_000, 32_000, 8_000, 32_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 600)
        .network("Up to 25 Gigabit")
        .network_bandwidth(10.0, 25.0)
        .ena_queues(GR6_ENA_QUEUES_PER_INTERFACE)
        .gpus(1, L4_ACCELERATOR.0, NVIDIA, L4_ACCELERATOR.1, GRAPHICS_AND_ML_AI_WORKLOADS)
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("gr6.8xlarge")
        .cores_in_steps_of(2)
        .ebs(16_000, 64_000, 16_000, 64_000)
        .dedicated_ebs_attachments(32)
        .instance_store(2, 450)
        .network("25 Gigabit")
        .ena_queues(GR6_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .gpus(1, L4_ACCELERATOR.0, NVIDIA, L4_ACCELERATOR.1, GRAPHICS_AND_ML_AI_WORKLOADS)
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    // Gr6f — the memory-rich graphics family's fractional size: the same 3rd generation AMD
    // EPYC host at the same sustained frequency as every other size carved out of it, and a
    // SHARE of the same L4 accelerator rather than a device of its own — the `f` of the name
    // being that fraction. It is published with the `4xlarge`'s own 8,000 Mbps and
    // 32,000 IOPS of dedicated EBS bandwidth and one 450 GB local NVMe device rather than the
    // 600 GB one of the `gr6` size of that name. Its EBS volumes are attached to EBS hardware
    // of the type's own, so its 32 attachments are the volumes' own; it is not offered on a
    // Dedicated Host, ENA Express is not offered on the family, it is not migrated to another
    // host on a user-initiated reboot and carries no local clock, and it takes no interface
    // attachment from a secondary network, so it publishes none of the addresses such an
    // interface would take. Its network column is the one the `gr6` size of the same width
    // publishes: a share of the host's network bursting to the family's 25 Gigabit ceiling.
    PublishedInstanceTypeFacts::of("gr6f.4xlarge")
        .ebs(8_000, 32_000, 8_000, 32_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 450)
        .network("Up to 25 Gigabit")
        .network_bandwidth(10.0, 25.0)
        .ena_queues(GR6_ENA_QUEUES_PER_INTERFACE)
        .fractional_gpu(
            HALF_GPU_PARTITION,
            L4_ACCELERATOR.0,
            NVIDIA,
            HALF_L4_MEMORY_MIB,
            GRAPHICS_WORKLOAD,
        )
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    // G6f — the sixth generation graphics family's fractional sizes: the same 3rd generation
    // AMD EPYC host and the same L4 accelerator as the `g6` family, carved so that a size holds
    // a SHARE of one device rather than a device of its own. The fraction a size holds is its
    // share of the vCPUs the whole device is offered with — the `4xlarge` holding the half its
    // memory-rich twin publishes, and each narrower size half of that again down to the eighth
    // the device is carved into at the finest, which the two narrowest sizes share. Every size's
    // EBS volumes are attached to EBS hardware of the type's own, so the 32 attachments each
    // publishes are the volumes' own, and its EBS figures are the family's rate of 500 Mbps per
    // vCPU with four I/O operations per second for each Mbps, bursting above what the narrow
    // sizes sustain to the 5,000 Mbps and 20,000 IOPS of their published column. No size is
    // offered on a Dedicated Host, none is migrated to another host on a user-initiated reboot,
    // none carries a local clock, ENA Express is not offered on the family and none takes an
    // interface attachment from a secondary network.
    PublishedInstanceTypeFacts::of("g6f.large")
        .ebs(1_000, 4_000, 5_000, 20_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 125)
        .network("Up to 10 Gigabit")
        .ena_queues(GR6_ENA_QUEUES_PER_INTERFACE)
        .fractional_gpu(
            EIGHTH_GPU_PARTITION,
            L4_ACCELERATOR.0,
            NVIDIA,
            EIGHTH_L4_MEMORY_MIB,
            GRAPHICS_WORKLOAD,
        )
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6f.xlarge")
        .ebs(2_000, 8_000, 5_000, 20_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 250)
        .network("Up to 10 Gigabit")
        .ena_queues(GR6_ENA_QUEUES_PER_INTERFACE)
        .fractional_gpu(
            EIGHTH_GPU_PARTITION,
            L4_ACCELERATOR.0,
            NVIDIA,
            EIGHTH_L4_MEMORY_MIB,
            GRAPHICS_WORKLOAD,
        )
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6f.2xlarge")
        .ebs(4_000, 16_000, 5_000, 20_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 450)
        .network("Up to 10 Gigabit")
        .ena_queues(GR6_ENA_QUEUES_PER_INTERFACE)
        .fractional_gpu(
            QUARTER_GPU_PARTITION,
            L4_ACCELERATOR.0,
            NVIDIA,
            QUARTER_L4_MEMORY_MIB,
            GRAPHICS_WORKLOAD,
        )
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6f.4xlarge")
        .ebs(8_000, 32_000, 8_000, 32_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 600)
        .network("Up to 25 Gigabit")
        .network_bandwidth(10.0, 25.0)
        .ena_queues(GR6_ENA_QUEUES_PER_INTERFACE)
        .fractional_gpu(
            HALF_GPU_PARTITION,
            L4_ACCELERATOR.0,
            NVIDIA,
            HALF_L4_MEMORY_MIB,
            GRAPHICS_WORKLOAD,
        )
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    // G6 — the sixth generation graphics family: NVIDIA L4 accelerators on a 3rd generation
    // AMD EPYC at a sustained 3.4 GHz, with 4 GiB of system memory per vCPU (the general
    // purpose ratio its family letter gives, which is why no row below publishes its memory)
    // and local NVMe devices whose count and size are each size's own rather than a multiple
    // of the family's smallest. Its EBS volumes are attached to EBS hardware of the type's own
    // rather than out of the pool shared with its interfaces and local devices, so every size
    // publishes a limit of its own, and that limit grows with the share of the host the size
    // holds: a quarter of it and below publish 32, a third 48, a half 64 and the whole host
    // 128 — the three largest rungs of that ladder being DERIVED from it rather than read off
    // the published table, with the half-host rung confirmed by the sibling `g6e` family's
    // recorded figure for the same share. Every EBS figure of the family holds four I/O
    // operations per second for each Mbps of bandwidth, and the bandwidth is 500 Mbps per vCPU
    // up to the `8xlarge` and the host's own rate above it — dedicated from the `4xlarge` up,
    // while the two sizes below it burst above the share they sustain to 5,000 Mbps and the
    // 20,000 IOPS that go with it. The sustained figure of those two sizes is DERIVED from the
    // family's rate too: AWS publishes one per type and the recorded figures for these two are
    // not among the ones this catalog has.
    // The family is offered on a Dedicated Host at the two widths a host of it is allocated —
    // the size that holds half the accelerated host and the one that holds the whole of it —
    // and on no narrower size; no size of it is migrated to another host
    // on a user-initiated reboot and none carries a local clock; the Elastic Fabric Adapter is
    // offered from the size that holds a dedicated share of the host's network up, while ENA
    // Express is offered on the size that holds the whole host alone. No size takes an
    // interface attachment from a secondary network, so each publishes none of the addresses
    // such an interface would take. Its accelerator is published for machine learning work and
    // for graphics, in that order, and the queues one interface is given by default are the
    // share of its host's network card the size holds.
    PublishedInstanceTypeFacts::of("g6.xlarge")
        .ebs(2_000, 8_000, 5_000, 20_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 250)
        .network("Up to 10 Gigabit")
        .gpus(1, L4_ACCELERATOR.0, NVIDIA, L4_ACCELERATOR.1, ML_AI_AND_GRAPHICS_WORKLOADS)
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6.2xlarge")
        .ebs(4_000, 16_000, 5_000, 20_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 450)
        .network("Up to 10 Gigabit")
        .gpus(1, L4_ACCELERATOR.0, NVIDIA, L4_ACCELERATOR.1, ML_AI_AND_GRAPHICS_WORKLOADS)
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6.4xlarge")
        .ebs(8_000, 32_000, 8_000, 32_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 600)
        .network("Up to 25 Gigabit")
        // What this size SUSTAINS under that ceiling is the figure published for it, which is
        // the one its memory-rich twin on the same host publishes at the same width — not the
        // share its vCPUs would count off the host.
        .network_bandwidth(10.0, 25.0)
        .gpus(1, L4_ACCELERATOR.0, NVIDIA, L4_ACCELERATOR.1, ML_AI_AND_GRAPHICS_WORKLOADS)
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6.8xlarge")
        .ebs(16_000, 64_000, 16_000, 64_000)
        .dedicated_ebs_attachments(32)
        .instance_store(2, 450)
        .network_bandwidth(25.0, 25.0)
        .efa(1)
        .gpus(1, L4_ACCELERATOR.0, NVIDIA, L4_ACCELERATOR.1, ML_AI_AND_GRAPHICS_WORKLOADS)
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6.12xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(32)
        .instance_store(4, 940)
        .network_bandwidth(40.0, 40.0)
        .efa(1)
        .gpus(4, L4_ACCELERATOR.0, NVIDIA, L4_ACCELERATOR.1, ML_AI_AND_GRAPHICS_WORKLOADS)
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6.16xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        // Half again the volumes of the quarter-host sizes: this size holds a THIRD of the
        // accelerated host's vCPUs, and its published limit sits between their 32 and the 64 of
        // the half-host size below. DERIVED from that ladder, not from the published table.
        .dedicated_ebs_attachments(48)
        .instance_store(2, 940)
        .network_bandwidth(25.0, 25.0)
        .efa(1)
        .gpus(1, L4_ACCELERATOR.0, NVIDIA, L4_ACCELERATOR.1, ML_AI_AND_GRAPHICS_WORKLOADS)
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6.24xlarge")
        .ebs(30_000, 120_000, 30_000, 120_000)
        // Twice the volumes of the quarter-host sizes: this size holds half the accelerated
        // host, and the same share of the sibling `g6e` family — the one whose published figure
        // for it is recorded — publishes twice their 32.
        .dedicated_ebs_attachments(64)        .instance_store(4, 940)
        .network_bandwidth(50.0, 50.0)
        // The cores of this size are taken a slice of the host's processor at a time, so the
        // counts it publishes are the multiples of that slice up to its own cores rather than
        // every count up to them.
        .cores_in_steps_of(G6_HALF_HOST_CORE_STEP)
        // A size that holds half the accelerated host is handed half the queues of that host's
        // network card for each interface, where the sizes that hold a quarter of it and below
        // are handed the step of the ladder their share carries.
        .ena_queues(ACCELERATED_HALF_CARD_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .gpus(4, L4_ACCELERATOR.0, NVIDIA, L4_ACCELERATOR.1, ML_AI_AND_GRAPHICS_WORKLOADS)
        .processor("AMD", 3.4)
        // The two sizes that hold half the accelerated host and the whole of it ARE offered on a
        // Dedicated Host: a host of this family is allocated at those widths, which is what makes
        // the answer the type's own rather than the family's.
        .dedicated_hosts(true)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6.48xlarge")
        .ebs(60_000, 240_000, 60_000, 240_000)
        // The size that holds the WHOLE accelerated host carries the whole host's EBS
        // hardware, which is twice what the half-host size above publishes. DERIVED from that
        // ladder, not from the published table.
        .dedicated_ebs_attachments(128)
        .instance_store(8, 940)
        .network_bandwidth(100.0, 100.0)
        // The size that holds the WHOLE accelerated host is handed the whole queue count of its
        // network card for each interface.
        .ena_queues(ACCELERATED_WHOLE_CARD_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .gpus(8, L4_ACCELERATOR.0, NVIDIA, L4_ACCELERATOR.1, ML_AI_AND_GRAPHICS_WORKLOADS)
        .processor("AMD", 3.4)
        .dedicated_hosts(true)
        // The whole host's adapter is this size's own, which is the hardware ENA Express runs
        // on, so this size alone of the family is offered it.
        .ena_srd(true)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    // G6e — the sixth generation graphics family's `e` variant: NVIDIA L40S accelerators of 48
    // GB on the same 3rd generation AMD EPYC the G6 family runs on and at the same sustained
    // 3.4 GHz, with 8 GiB of system memory per vCPU — TWICE the ratio its family letter gives,
    // which is why every row below publishes its memory. Its local NVMe devices are the
    // published ones, count and size each the type's own: one device up to the `4xlarge`, two
    // from the `8xlarge` up — of 450, 1,900 and 950 GB as the ladder climbs — and four of the
    // family's 1,900 GB device on the size that holds the whole host.
    // It reads its own rows of "Amazon EBS optimized instance types", four I/O operations per
    // second for each Mbps of bandwidth throughout: 500 Mbps per vCPU on the `4xlarge` and the
    // `8xlarge`, the host's own 312.5 Mbps per vCPU above them, and half the family's dedicated
    // rate on the two narrowest sizes, which burst above what they sustain to the 5,000 Mbps
    // their published column states. Its volumes are attached to EBS hardware of the type's own
    // rather than out of the pool shared with its interfaces and local devices, so every size
    // publishes a limit of its own that grows with the share of the host it holds: 32 up to a
    // quarter of it, 48 for a third, the recorded 64 for a half and 128 for the whole host, the
    // three rungs beside that recorded one being DERIVED from it the way the G6 family's are.
    // The network figure is the family's own published column, well above the general purpose
    // host's: the two narrowest sizes burst up to 20 Gigabit, and from the `4xlarge` up each
    // size holds a dedicated share — one adapter's 100 Gigabit on the `12xlarge`, and the two and
    // four adapters of the wider sizes together, which is why those two publish several network
    // cards. The Elastic Fabric Adapter is offered from the size that holds a dedicated share
    // up, ONE per network card, so the sizes that hold two and four of the host's cards publish
    // two and four of them; ENA Express on the sizes that carry several of the host's
    // accelerators and the adapter
    // that goes with them, and a Dedicated Host only on the two sizes that hold half the host's
    // accelerators or more. No size is migrated to another host on a user-initiated reboot and
    // none carries a local clock; none takes an interface attachment from a secondary network,
    // so each publishes none of the addresses such an interface would take. The cores of every
    // size from the `8xlarge` up sit on both of the host's processor sockets and are taken one
    // per socket, so each publishes the even counts alone; the narrower sizes publish every
    // count.
    // Each interface is given the queues of the adapter the size's network card carries — the
    // [`L40S_ENA_QUEUES_PER_INTERFACE`] of a WHOLE card on the sizes that hold one or more, and
    // the [`L40S_SHARED_CARD_ENA_QUEUES_PER_INTERFACE`] of a share of one on the sizes below
    // them — and
    // one card of it takes [`L40S_INTERFACES_PER_CARD`] interfaces — so the sizes that hold more
    // than one card publish that count multiplied by their cards, which is the limit the
    // INSTANCE carries. Its accelerator is published for graphics work beside machine learning,
    // the device being a graphics part that also runs inference.
    PublishedInstanceTypeFacts::of("g6e.xlarge")
        .memory_gib(32)
        .ebs(1_000, 4_000, 5_000, 20_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 250)
        .network("Up to 20 Gigabit")
        // The share this size sustains under that ceiling: its vCPUs at the rate the family's
        // first dedicated size publishes — 20 Gigabit across the 16 vCPUs of the `4xlarge`.
        .network_bandwidth(5.0, 20.0)
        .ena_queues(L40S_SHARED_CARD_ENA_QUEUES_PER_INTERFACE)
        .gpus(
            1,
            L40S_ACCELERATOR.0,
            NVIDIA,
            L40S_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6e.2xlarge")
        .memory_gib(64)
        .ebs(2_000, 8_000, 5_000, 20_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 450)
        .network("Up to 20 Gigabit")
        .network_bandwidth(10.0, 20.0)
        .ena_queues(L40S_SHARED_CARD_ENA_QUEUES_PER_INTERFACE)
        .gpus(
            1,
            L40S_ACCELERATOR.0,
            NVIDIA,
            L40S_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6e.4xlarge")
        .memory_gib(128)
        .ebs(8_000, 32_000, 8_000, 32_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, 600)
        .network_bandwidth(20.0, 20.0)
        .ena_queues(L40S_SHARED_CARD_ENA_QUEUES_PER_INTERFACE)
        .gpus(
            1,
            L40S_ACCELERATOR.0,
            NVIDIA,
            L40S_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6e.8xlarge")
        .memory_gib(256)
        .cores_in_steps_of(2)
        .ebs(16_000, 64_000, 16_000, 64_000)
        .dedicated_ebs_attachments(32)
        .instance_store(2, 450)
        .network_bandwidth(25.0, 25.0)
        .ena_queues(L40S_SHARED_CARD_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .gpus(
            1,
            L40S_ACCELERATOR.0,
            NVIDIA,
            L40S_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6e.12xlarge")
        .memory_gib(384)
        .cores_in_steps_of(2)
        .ebs(20_000, 80_000, 20_000, 80_000)
        .dedicated_ebs_attachments(32)
        .instance_store(2, 1_900)
        .interfaces(L40S_INTERFACES_PER_CARD)
        .network_bandwidth(100.0, 100.0)
        .ena_queues(L40S_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .gpus(
            4,
            L40S_ACCELERATOR.0,
            NVIDIA,
            L40S_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(true)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6e.16xlarge")
        .memory_gib(512)
        .cores_in_steps_of(2)
        .ebs(20_000, 80_000, 20_000, 80_000)
        // A third of the accelerated host, whose published limit sits between the 32 of the
        // quarter-host sizes and the 64 of the half-host one. DERIVED from that ladder.
        .dedicated_ebs_attachments(48)
        .instance_store(2, 950)
        .network_bandwidth(35.0, 35.0)
        .ena_queues(L40S_SHARED_CARD_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .gpus(
            1,
            L40S_ACCELERATOR.0,
            NVIDIA,
            L40S_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.4)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6e.24xlarge")
        .memory_gib(768)
        .cores_in_steps_of(2)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .instance_store(2, 1_900)
        // Two cards of [`L40S_INTERFACES_PER_CARD`] interfaces each.
        .interfaces(2 * L40S_INTERFACES_PER_CARD)
        .network_bandwidth(200.0, 200.0)
        .ena_queues(L40S_ENA_QUEUES_PER_INTERFACE)
        // One Elastic Fabric Adapter per network card: this size holds two of the host's four.
        .efa(2)
        .gpus(
            4,
            L40S_ACCELERATOR.0,
            NVIDIA,
            L40S_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.4)
        .ena_srd(true)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("g6e.48xlarge")
        .memory_gib(1_536)
        .cores_in_steps_of(2)
        .ebs(60_000, 240_000, 60_000, 240_000)
        // The size that holds the WHOLE accelerated host carries the whole host's EBS hardware,
        // which is twice what the half-host size above publishes. DERIVED from that ladder.
        .dedicated_ebs_attachments(128)
        .instance_store(4, 1_900)
        // Four cards of [`L40S_INTERFACES_PER_CARD`] interfaces each.
        .interfaces(4 * L40S_INTERFACES_PER_CARD)
        .network_bandwidth(400.0, 400.0)
        .ena_queues(L40S_ENA_QUEUES_PER_INTERFACE)
        // One Elastic Fabric Adapter per network card: this size holds all four of the host's.
        .efa(4)
        .gpus(
            8,
            L40S_ACCELERATOR.0,
            NVIDIA,
            L40S_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.4)
        // The four adapters of the whole host are this size's own, which is the hardware ENA
        // Express runs on.
        .ena_srd(true)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    // G5 — the fifth generation graphics family, NVIDIA A10G accelerators on a 2nd generation
    // AMD EPYC (7R32) at a sustained 3.3 GHz, 4 GiB of system memory per vCPU and ONE local
    // NVMe device at every size but the largest, whose size is the type's own rather than a
    // multiple of the family's `large`. It is NOT the latest generation of its family, and the
    // Dedicated Host it is offered on carries the whole host's accelerators, so only the two
    // sizes that hold four or more of them are offered one. Its adapter encrypts in-transit
    // traffic between instances, and the Elastic Fabric Adapter is offered from the size that
    // holds a dedicated share of the host's network up. Its EBS volumes come out of the shared
    // Nitro attachment pool, which the accelerators themselves also draw on, so the published
    // limit is below what the interfaces and the local devices alone would leave. The two
    // sizes with four accelerators and the one with eight take their interfaces from the
    // host's own share rather than their step of the size ladder, and the size that holds the
    // whole host publishes a volume limit of its own, well below the ladder of the sizes that
    // share it. No size of the family is
    // migrated to another host on a user-initiated reboot, and none carries a local clock.
    //
    // Its network figures are the family's own published "Network performance" column: the
    // 0.625 Gigabit per vCPU a size sustains, up to the dedicated share of the host its
    // accelerators carry, beside the ceiling the narrower sizes burst to — and each interface
    // is given the queues the family's adapter publishes for the size, eight on the two
    // narrowest sizes and the adapter's full thirty-two from the `4xlarge` up. Its accelerator
    // is published for graphics work beside machine learning, the device being a graphics part
    // that also runs inference.
    // The family is NOT the latest generation of its family: the recorded catalog reports
    // every size of it with that flag false, the G ladder having moved past it, which is why
    // each row below says so and why the family is named among the previous generation ones
    // that are still offered IPv6 addresses per interface.
    PublishedInstanceTypeFacts::of("g5.xlarge")
        .previous_generation()
        .ebs(700, 3_000, 3_500, 15_000)
        .ebs_attachments(25)
        .instance_store(1, 250)
        .network("Up to 10 Gigabit")
        .network_bandwidth(2.5, 10.0)
        .ena_queues(A10G_NARROW_ENA_QUEUES_PER_INTERFACE)
        .gpus(
            1,
            A10G_ACCELERATOR.0,
            NVIDIA,
            A10G_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.3)
        .encryption_in_transit(true)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("g5.2xlarge")
        .previous_generation()
        .ebs(850, 3_500, 3_500, 15_000)
        .ebs_attachments(25)
        .instance_store(1, 450)
        .network("Up to 10 Gigabit")
        .network_bandwidth(5.0, 10.0)
        .ena_queues(A10G_NARROW_ENA_QUEUES_PER_INTERFACE)
        .gpus(
            1,
            A10G_ACCELERATOR.0,
            NVIDIA,
            A10G_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.3)
        .encryption_in_transit(true)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("g5.4xlarge")
        .previous_generation()
        .ebs(4_750, 20_000, 4_750, 20_000)
        .ebs_attachments(25)
        .instance_store(1, 600)
        .network("Up to 25 Gigabit")
        .network_bandwidth(10.0, 25.0)
        .ena_queues(A10G_ENA_QUEUES_PER_INTERFACE)
        .gpus(
            1,
            A10G_ACCELERATOR.0,
            NVIDIA,
            A10G_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.3)
        .encryption_in_transit(true)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("g5.8xlarge")
        .previous_generation()
        .ebs(16_000, 65_000, 16_000, 65_000)
        .ebs_attachments(25)
        .instance_store(1, 900)
        .network_bandwidth(25.0, 25.0)
        .ena_queues(A10G_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .gpus(
            1,
            A10G_ACCELERATOR.0,
            NVIDIA,
            A10G_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.3)
        .encryption_in_transit(true)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("g5.12xlarge")
        .previous_generation()
        .ebs(16_000, 65_000, 16_000, 65_000)
        .ebs_attachments(22)
        .instance_store(1, 3_800)
        .network_bandwidth(40.0, 40.0)
        .interfaces(15)
        .ipv4_per_interface(50)
        .ena_queues(A10G_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .gpus(
            4,
            A10G_ACCELERATOR.0,
            NVIDIA,
            A10G_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.3)
        .encryption_in_transit(true)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("g5.16xlarge")
        .previous_generation()
        .ebs(16_000, 65_000, 16_000, 65_000)
        .ebs_attachments(25)
        .instance_store(1, 1_900)
        .network_bandwidth(25.0, 25.0)
        .interfaces(8)
        .ipv4_per_interface(30)
        .ena_queues(A10G_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .gpus(
            1,
            A10G_ACCELERATOR.0,
            NVIDIA,
            A10G_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.3)
        .encryption_in_transit(true)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("g5.24xlarge")
        .previous_generation()
        .ebs(19_000, 80_000, 19_000, 80_000)
        .ebs_attachments(22)
        .instance_store(1, 3_800)
        .network_bandwidth(50.0, 50.0)
        .ena_queues(A10G_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .gpus(
            4,
            A10G_ACCELERATOR.0,
            NVIDIA,
            A10G_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.3)
        .dedicated_hosts(true)
        .encryption_in_transit(true)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("g5.48xlarge")
        .previous_generation()
        .ebs(19_000, 80_000, 19_000, 80_000)
        // The size that holds the WHOLE accelerated host publishes a volume limit of its own,
        // well below the ladder of the sizes that share that host: AWS states it per instance
        // type, and no rule over the other rows of the family yields it.
        .ebs_attachments(A10G_WHOLE_HOST_EBS_ATTACHMENTS)
        .instance_store(2, 3_800)
        .network_bandwidth(100.0, 100.0)
        .interfaces(7)
        .ena_queues(A10G_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .gpus(
            8,
            A10G_ACCELERATOR.0,
            NVIDIA,
            A10G_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AMD", 3.3)
        .dedicated_hosts(true)
        .encryption_in_transit(true)
        .host_features(false, false),
    // G5g — the graphics family on AWS Graviton2 at a sustained 2.5 GHz with NVIDIA T4g
    // accelerators: 2 GiB of system memory per vCPU, HALF the general purpose ratio its family
    // letter would give, and NO local instance store at any size, which is also why CloudWatch
    // action based recovery is offered on every virtualized size. Its two largest sizes carry
    // two accelerators where the rest carry one. The Dedicated Host carries the whole host, so
    // only the sizes that hold it are offered one. Its EBS volumes come out of the shared
    // Nitro attachment pool, which the accelerators draw on too.
    //
    // Its network figures are the family's own published "Network performance" column: the
    // 0.3125 Gigabit per vCPU a size sustains, up to the dedicated share of the host it holds,
    // beside the ceiling the narrower sizes burst to — and each interface of every size is
    // given the eight ENA queues this family's adapter hands out, whatever the size's vCPUs.
    // Its accelerator is published for graphics work beside machine learning, the device being
    // a graphics part that also runs inference.
    PublishedInstanceTypeFacts::of("g5g.xlarge")
        .memory_gib(8)
        .no_instance_store()
        .ebs(1_188, 6_000, 4_750, 20_000)
        .ebs_attachments(26)
        .network("Up to 10 Gigabit")
        .network_bandwidth(1.25, 10.0)
        .ena_queues(T4G_ENA_QUEUES_PER_INTERFACE)
        .gpus(
            1,
            T4G_ACCELERATOR.0,
            NVIDIA,
            T4G_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AWS", 2.5)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("g5g.2xlarge")
        .memory_gib(16)
        .no_instance_store()
        .ebs(2_375, 12_000, 4_750, 20_000)
        .ebs_attachments(26)
        .network("Up to 10 Gigabit")
        .network_bandwidth(2.5, 10.0)
        .ena_queues(T4G_ENA_QUEUES_PER_INTERFACE)
        .gpus(
            1,
            T4G_ACCELERATOR.0,
            NVIDIA,
            T4G_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AWS", 2.5)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("g5g.4xlarge")
        .memory_gib(32)
        .no_instance_store()
        .ebs(4_750, 20_000, 4_750, 20_000)
        .ebs_attachments(26)
        .network("Up to 10 Gigabit")
        .network_bandwidth(5.0, 10.0)
        .ena_queues(T4G_ENA_QUEUES_PER_INTERFACE)
        .gpus(
            1,
            T4G_ACCELERATOR.0,
            NVIDIA,
            T4G_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AWS", 2.5)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("g5g.8xlarge")
        .memory_gib(64)
        .no_instance_store()
        .ebs(9_500, 40_000, 9_500, 40_000)
        .ebs_attachments(26)
        .network_bandwidth(12.0, 12.0)
        .ena_queues(T4G_ENA_QUEUES_PER_INTERFACE)
        .gpus(
            1,
            T4G_ACCELERATOR.0,
            NVIDIA,
            T4G_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AWS", 2.5)
        .dedicated_hosts(false),
    PublishedInstanceTypeFacts::of("g5g.16xlarge")
        .memory_gib(128)
        .no_instance_store()
        .ebs(19_000, 80_000, 19_000, 80_000)
        .ebs_attachments(25)
        .network_bandwidth(25.0, 25.0)
        .ena_queues(T4G_ENA_QUEUES_PER_INTERFACE)
        .gpus(
            2,
            T4G_ACCELERATOR.0,
            NVIDIA,
            T4G_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AWS", 2.5),
    PublishedInstanceTypeFacts::of("g5g.metal")
        .memory_gib(128)
        .no_instance_store()
        .ebs(19_000, 80_000, 19_000, 80_000)
        // A bare metal instance has no hypervisor passing an accelerator or a local device
        // through to it, so neither draws on the attachment pool its volumes come out of, and
        // the pool itself is the larger one the whole host carries.
        .ebs_attachments(31)
        .network_bandwidth(25.0, 25.0)
        .ena_queues(T4G_ENA_QUEUES_PER_INTERFACE)
        // The packets of a session are copied by the host's own card, which a bare metal
        // instance still has, so this family's whole-host size is offered Traffic Mirroring.
        .traffic_mirroring(true)
        .gpus(
            2,
            T4G_ACCELERATOR.0,
            NVIDIA,
            T4G_ACCELERATOR.1,
            GRAPHICS_AND_ML_AI_WORKLOADS,
        )
        .processor("AWS", 2.5)
        // The move to another host is the HOST's to make on a bare metal instance, which has
        // no hypervisor to make it, and there is no local clock on this hardware generation.
        .host_features(true, false),
    // P5 — the accelerated family whose devices are NVIDIA H100 Tensor Core GPUs, 3rd
    // generation AMD EPYC at a sustained 3.6 GHz: EIGHT accelerators of 80 GiB each on the
    // size that holds the whole host, and ONE on the quarter-size rung below it. Nothing about
    // the family follows the general purpose ratios its size multiplier would give: the whole
    // host carries 192 vCPUs with 2 TiB of memory, 8 local 3,840 GB NVMe devices and 3,200
    // Gigabit of network bandwidth spread over 32 network cards of two interfaces each, with an
    // Elastic Fabric Adapter on every one of them; the smaller size carries a sixteenth of
    // those vCPUs with 256 GiB, one of the devices, 100 Gigabit of network on its single card
    // and one Elastic Fabric Adapter.
    //
    // Its EBS volumes are attached to EBS hardware of the type's own rather than out of the
    // pool shared with its interfaces and local devices, so each size publishes a limit of its
    // own, and its EBS bandwidth is dedicated at both sizes. Neither size is offered on a
    // Dedicated Host, ENA Express is not offered on the family — the Elastic Fabric Adapter
    // carrying its collective traffic instead — and the traffic between two of its instances is
    // encrypted automatically by the network card that carries it. A reboot migration cannot
    // carry the data of the local devices over to another host, so neither size is migrated on a
    // user-initiated reboot; neither takes an interface attachment from a secondary network,
    // so each publishes none of the addresses such an interface would take. The size that holds
    // the whole host holds every core of both of its processors, and the counts it can be
    // configured with are the ones that processor publishes at that width.
    PublishedInstanceTypeFacts::of("p5.4xlarge")
        .memory_gib(256)
        // An eighth of the whole host's EBS hardware, the share the ONE accelerator this size
        // holds carries: an eighth of its bandwidth and an eighth of its I/O operations.
        .ebs(10_000, 32_500, 10_000, 32_500)
        .dedicated_ebs_attachments(32)
        .instance_store(1, H100_LOCAL_DEVICE_GB)
        .network_bandwidth(100.0, 100.0)
        .efa(1)
        .interfaces(4)
        .gpus(
            1,
            H100_ACCELERATOR.0,
            NVIDIA,
            H100_ACCELERATOR.1,
            ML_AI_WORKLOAD,
        )
        .processor("AMD", EPYC_MILAN_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .ena_srd(true)
        .encryption_in_transit(true)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("p5.48xlarge")
        .memory_gib(2_048)
        // Every core of both of the host's processors, which publish the counts a size of that
        // width can be configured with.
        .valid_cores(MILAN_96_CORE_VALID_CORES)
        .ebs(80_000, 260_000, 80_000, 260_000)
        .dedicated_ebs_attachments(64)
        .instance_store(8, H100_LOCAL_DEVICE_GB)
        // The whole instance's 3,200 Gigabit is the "Network performance" column of its row,
        // while the Gbps figure beside it is what ONE of its 32 network cards carries — and so is
        // the column that card publishes for itself, which names the card's own rate rather than
        // restating the instance's.
        .network("3200 Gigabit")
        .network_bandwidth(100.0, 100.0)
        .network_card(P5_CARD_PERFORMANCE)
        .ena_queues(ACCELERATED_WHOLE_CARD_ENA_QUEUES_PER_INTERFACE)
        .efa(32)
        .interfaces(64)
        .gpus(
            8,
            H100_ACCELERATOR.0,
            NVIDIA,
            H100_ACCELERATOR.1,
            ML_AI_WORKLOAD,
        )
        .processor("AMD", EPYC_MILAN_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .ena_srd(true)
        .encryption_in_transit(true)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    // P5e — the same host with the accelerator of the generation above it: EIGHT NVIDIA H200
    // Tensor Core GPUs of 141 GiB each on the size that holds the whole host, which is what
    // makes the type an accelerated one at all. Everything else is that host's own published
    // figures, none of which follows from the 48-times size multiplier: 192 vCPUs with 2 TiB of
    // memory, eight local 3,800 GB NVMe devices, 3,200 Gigabit of network spread over 32 cards
    // of two interfaces each with an Elastic Fabric Adapter on every one of them, EBS hardware
    // of its own carrying 80,000 Mbps and 260,000 IOPS with a volume limit of the type's own,
    // and the 3rd generation AMD EPYC processor of the host. It is not offered on a Dedicated
    // Host, the traffic between two of its instances is encrypted by the card that carries it,
    // and the data of its local devices is what a reboot migration cannot carry over, so it is
    // not offered that.
    PublishedInstanceTypeFacts::of("p5e.48xlarge")
        .memory_gib(2_048)
        .valid_cores(MILAN_96_CORE_VALID_CORES)
        .ebs(80_000, 260_000, 80_000, 260_000)
        .dedicated_ebs_attachments(64)
        .instance_store(8, H100_LOCAL_DEVICE_GB)
        // The whole instance's 3,200 Gigabit is the "Network performance" column of its row,
        // while the Gbps figure beside it is what ONE of its 32 network cards carries, which is
        // also the column that card publishes for itself.
        .network("3200 Gigabit")
        .network_bandwidth(100.0, 100.0)
        .network_card(P5_CARD_PERFORMANCE)
        .ena_queues(ACCELERATED_WHOLE_CARD_ENA_QUEUES_PER_INTERFACE)
        .efa(32)
        .interfaces(64)
        .gpus(
            8,
            H200_ACCELERATOR.0,
            NVIDIA,
            H200_ACCELERATOR.1,
            ML_AI_WORKLOAD,
        )
        .processor("AMD", EPYC_MILAN_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .ena_srd(true)
        .encryption_in_transit(true)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    // P5en — the same EIGHT NVIDIA H200 accelerators as the row above on a host of its own: an
    // Intel processor rather than the AMD one, EBS hardware carrying the newest accelerated
    // families' 100,000 Mbps and 400,000 IOPS (so its 64 volume attachments are the EBS devices'
    // own limit rather than a share of the Nitro pool), the same eight 3,800 GB local NVMe
    // devices and 2 TiB of system memory, and the same 3,200 Gigabit of network carried on HALF
    // as many cards — [`P5EN_NETWORK_CARDS`] of [`P5EN_CARD_GBPS`] Gigabit, each with an Elastic
    // Fabric Adapter of its own, so each card publishes twice what a card of the row above does.
    // Its guest holds whole cards, so each of its interfaces is given the full queue count of the
    // adapter one carries. Like every accelerated family it is offered on no Dedicated Host, the
    // traffic between two of its instances is encrypted by the card that carries it, the data of
    // its local devices is what a reboot migration cannot carry over to another host, it takes no
    // interface attachment from a secondary network — so no private address at all is available
    // on one — and the packets of a session cannot be copied under its guest.
    PublishedInstanceTypeFacts::of("p5en.48xlarge")
        .memory_gib(2_048)
        .ebs(100_000, 400_000, 100_000, 400_000)
        .dedicated_ebs_attachments(64)
        .instance_store(8, H100_LOCAL_DEVICE_GB)
        // The whole instance's 3,200 Gigabit is the "Network performance" column of its row,
        // while the Gbps figure beside it is what ONE of its cards carries — and so is the column
        // that card publishes for itself.
        .network(P5EN_PERFORMANCE)
        .network_bandwidth(P5EN_CARD_GBPS, P5EN_CARD_GBPS)
        .network_card(P5EN_CARD_PERFORMANCE)
        .ena_queues(ACCELERATED_WHOLE_CARD_ENA_QUEUES_PER_INTERFACE)
        .efa(P5EN_NETWORK_CARDS)
        .gpus(
            8,
            H200_ACCELERATOR.0,
            NVIDIA,
            H200_ACCELERATOR.1,
            ML_AI_WORKLOAD,
        )
        .processor("Intel", P5EN_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .ena_srd(true)
        .encryption_in_transit(true)
        .traffic_mirroring(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    // P3dn — the network optimized size of the Volta accelerated family, 2nd generation Intel
    // Xeon Platinum (8175M) at a sustained 2.5 GHz: EIGHT V100 accelerators of 32 GiB each,
    // 768 GiB of system memory and two local 900 GB NVMe devices, none of which follows from the
    // 24-times size multiplier its name carries. Its EBS figures are its own row of "Amazon EBS
    // optimized instance types" — 19,000 Mbps and 80,000 IOPS, dedicated at its one size — and
    // its volumes come out of the pool shared with its interfaces and its local devices, which
    // leaves the published 17.
    //
    // The whole host's 100 Gigabit is carried on one card, whose interfaces are given the
    // thirty-two ENA queues of a network optimized adapter rather than the eight a general
    // purpose one hands out, and an Elastic Fabric Adapter is offered beside them. The virtual
    // trusted platform module arrives on a later hardware generation, so the type is published
    // without it, and a reboot migration cannot carry the data of its local devices over to
    // another host, so it is not offered that either; there is no local PTP hardware clock on
    // this generation.
    PublishedInstanceTypeFacts::of("p3dn.24xlarge")
        .memory_gib(768)
        // Its cores are published the way the host's width publishes them: two at a time, from
        // the quarter of its own cores that is the smallest configuration the hardware is
        // offered with — the column every 48-core size of this generation carries.
        .cores_in_steps_of(2)
        .cores_from(4)
        .ebs(19_000, 80_000, 19_000, 80_000)
        .ebs_attachments(17)
        .instance_store(2, 900)
        .ena_queues(V100_ENA_QUEUES_PER_INTERFACE)
        .efa(1)
        .gpus(
            8,
            V100_ACCELERATOR.0,
            NVIDIA,
            V100_ACCELERATOR.1,
            ML_AI_WORKLOAD,
        )
        .processor("Intel", V100_SUSTAINED_GHZ)
        .nitro_tpm(false)
        .host_features(false, false),
    // P4d and P4de — the accelerated family whose devices are NVIDIA A100 Tensor Core GPUs, EIGHT
    // of them on the size that holds the whole host: 40 GiB apiece on the family's own size and 80
    // on its `e` variant, which is what makes each type an accelerated one at all. None of the rest
    // follows from the 24-times size multiplier either: the host carries eight local 1,000 GB NVMe
    // devices, EBS hardware of its own holding the 19,000 Mbps and 80,000 IOPS of its row of
    // "Amazon EBS optimized instance types" dedicated, with a volume limit of the type's own, and
    // FOUR Elastic Fabric Adapters, one on each of the four network cards
    // ([`super::super::MULTI_NETWORK_CARD_TYPES`] names both sizes).
    //
    // The traffic between two instances of the family is encrypted automatically by the card that
    // carries it; the virtual trusted platform module arrives on a later hardware generation, so
    // neither type publishes one; each boots in legacy BIOS mode alone; and a reboot migration
    // cannot carry the data of the local devices over to another host, so neither type is offered
    // it, nor the local PTP hardware clock of a later generation. The family's own size is offered
    // on a Dedicated Host and its `e` variant is not, the published list of the types a host is
    // offered for naming the one and not the other.
    PublishedInstanceTypeFacts::of("p4d.24xlarge")
        .ebs(19_000, 80_000, 19_000, 80_000)
        .dedicated_ebs_attachments(28)
        .instance_store(8, A100_LOCAL_DEVICE_GB)
        .efa(4)
        .gpus(
            8,
            A100_ACCELERATOR.0,
            NVIDIA,
            A100_ACCELERATOR.1,
            ML_AI_WORKLOAD,
        )
        .encryption_in_transit(true)
        .nitro_tpm(false)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("p4de.24xlarge")
        .ebs(19_000, 80_000, 19_000, 80_000)
        .dedicated_ebs_attachments(28)
        .instance_store(8, A100_LOCAL_DEVICE_GB)
        .efa(4)
        // The same eight accelerators with twice the memory apiece, which is what its `e` names.
        .gpus(
            8,
            A100_ACCELERATOR.0,
            NVIDIA,
            A100_EXTENDED_MEMORY_MIB,
            ML_AI_WORKLOAD,
        )
        .dedicated_hosts(false)
        .encryption_in_transit(true)
        .nitro_tpm(false)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(false, false),
];

/// The accelerator the Volta accelerated family carries, and its published memory in MiB: a
/// 32 GiB device.
const V100_ACCELERATOR: (&str, i32) = ("V100", 32_768);

/// The ENA queues each interface of that family's network optimized size is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the full queue count of the network
/// optimized adapter its one card carries.
const V100_ENA_QUEUES_PER_INTERFACE: i32 = 32;

/// The sustained all-core frequency, in GHz, of the Intel Xeon Platinum that size is built on,
/// as its specification page publishes it.
const V100_SUSTAINED_GHZ: f64 = 2.5;

/// The accelerator the Hopper accelerated family carries, and its published memory in MiB: an
/// 80 GiB device.
const H100_ACCELERATOR: (&str, i32) = ("H100", 81_920);

/// The size, in GB, of ONE of that family's local NVMe devices: the host carries eight of
/// them, each the same 3.84 TB device the Blackwell families above hold.
const H100_LOCAL_DEVICE_GB: i64 = 3_800;

/// "The network performance of the network card" (`NetworkCardInfo$NetworkPerformance`) of ONE
/// card of that host: the 100 Gigabit the card itself carries, which is the figure its own column
/// names rather than the instance-wide total its 32 cards reach together.
const P5_CARD_PERFORMANCE: &str = "100 Gigabit";

/// The accelerator the Hopper generation's `e` family carries, and its published memory in MiB:
/// a 141 GiB device.
const H200_ACCELERATOR: (&str, i32) = ("H200", 144_384);

/// The network cards the Hopper generation's `en` family carries: half the cards of the `e`
/// family beside it, each carrying twice the bandwidth, and each offered an Elastic Fabric
/// Adapter of its own.
const P5EN_NETWORK_CARDS: i32 = 16;

/// The bandwidth, in Gbps, ONE of those cards carries: the instance's whole published figure
/// spread over [`P5EN_NETWORK_CARDS`] of them.
const P5EN_CARD_GBPS: f64 = 200.0;

/// "The network performance" the family's one size publishes: the figure its cards reach
/// together.
const P5EN_PERFORMANCE: &str = "3200 Gigabit";

/// And the column ONE of those cards publishes for itself, which names what that card carries
/// rather than restating the instance's.
const P5EN_CARD_PERFORMANCE: &str = "200 Gigabit";

/// The sustained all-core frequency, in GHz, of the Intel processor that family runs on, as its
/// specification page publishes it.
const P5EN_SUSTAINED_GHZ: f64 = 3.2;

/// The sustained all-core frequency, in GHz, of the 3rd generation AMD EPYC processor the
/// Hopper accelerated family runs on — the same figure the general purpose families built on
/// that processor publish.
const EPYC_MILAN_SUSTAINED_GHZ: f64 = 3.6;

/// The accelerator the Ampere accelerated family carries, and the published memory in MiB of the
/// device the family's own size holds: a 40 GiB one.
const A100_ACCELERATOR: (&str, i32) = ("A100", 40_960);

/// The published memory in MiB of the device the `e` variant of that family holds instead: the
/// same accelerator with twice the memory, an 80 GiB one.
const A100_EXTENDED_MEMORY_MIB: i32 = 81_920;

/// The size, in GB, of ONE of that family's local NVMe devices: the host carries eight of them.
const A100_LOCAL_DEVICE_GB: i64 = 1_000;
