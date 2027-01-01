// SPDX-License-Identifier: CC0-1.0

//! The published rows of the families whose accelerators are AWS Neuron devices, read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! An accelerated family publishes TWO inventories of the same devices: the Inference
//! accelerators (`InstanceTypeInfo$InferenceAcceleratorInfo`) and the Neuron devices
//! (`$NeuronInfo`), which name the NeuronCores one device carries and the version of those
//! cores beside its memory. Neither follows from the type's name, and neither does the number
//! of devices a size holds: the ladder hands a size one device for several steps and then the
//! host's whole set, so the count is a figure of the published specification rather than of the
//! size multiplier. Nor is the memory per vCPU the one the family's root would give.
//!
//! Each family's comment says where its figures come from: the family's own instance-type
//! specification page (vCPUs, memory, accelerators, network performance), the "Amazon EBS
//! optimized instance types" table (the four EBS figures), "Instance volume limits" (how many
//! volumes a type holds attached) and the published list of the types that encrypt in-transit
//! traffic.

use super::*;

/// The `UsageClassType` values a type offered neither a Capacity Block nor anything but
/// On-Demand and Spot publishes: a Capacity Block reserves the accelerated hardware a WHOLE
/// host at a time, so a size that holds less than one is not offered that class.
const ON_DEMAND_AND_SPOT_USAGE_CLASSES: &[&str] = &["on-demand", "spot"];

/// The Neuron device the first generation Trainium family carries, as `NeuronDeviceInfo$Name`
/// publishes it, with the NeuronCores one device carries, the version of those cores and the
/// memory of one device in MiB.
const TRAINIUM_DEVICE: (&str, i32, i32, i32) = ("Trainium", 2, 2, 32_768);

/// The core counts AWS publishes for the second generation inference family's `8xlarge`, as its
/// row of the "CPU cores and threads per CPU core per instance type" table lists them: the even
/// counts from four up to its own sixteen, and no count below four at all — a list no step, floor
/// or compute complex describes, which is why it is held whole.
const INF2_8XLARGE_VALID_CORES: &[i32] = &[4, 6, 8, 10, 12, 14, 16];

/// And the published list of its `24xlarge`: that same ladder up to sixteen, then the counts of
/// two thirds and of all of its 48 cores.
const INF2_24XLARGE_VALID_CORES: &[i32] = &[4, 6, 8, 10, 12, 14, 16, 32, 48];

/// And of the size that holds the whole host, whose 96 cores are published in fours up to
/// thirty-two and then as two thirds and all of them.
const INF2_48XLARGE_VALID_CORES: &[i32] = &[4, 8, 12, 16, 20, 24, 28, 32, 64, 96];

/// The EBS volumes the two widest sizes of that family hold attached, as "Instance volume limits"
/// publishes it for them: a figure of the host's pool rather than the pool less the accelerators
/// the derivation counts.
const INF2_WIDE_EBS_ATTACHMENTS: i32 = 28;

/// The ENA queues each interface of those two sizes is given by default: twice the eight the
/// narrower sizes' interfaces are handed, the adapter being at least half of the host's.
const INF2_WIDE_ENA_QUEUES_PER_INTERFACE: i32 = 16;

/// The sustained all-core frequency AWS publishes for the first generation inference family's
/// processor (`ProcessorInfo$SustainedClockSpeedInGhz`): the figure its own specification page
/// carries, which is below the turbo frequency of the same part.
const INF1_SUSTAINED_GHZ: f64 = 2.5;

/// The network bandwidth, in Gbps, each of the two narrowest sizes of that family SUSTAINS: the
/// figure its published row carries under the ceiling its column names, which is the family's
/// own rather than the share of the host the size's vCPUs come to — the two sizes publish ONE
/// figure though one is twice the other's width.
const INF1_NARROW_BASELINE_GBPS: f64 = 5.0;

/// And the ceiling those rows name, which is the whole figure the two wider sizes carry: the
/// `Up to 25 Gigabit` of their published column.
const INF1_BURST_GBPS: f64 = 25.0;

/// The ENA queues each interface of the family is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the published count of the adapter its
/// host carries, which every size of the family publishes whatever its vCPUs come to.
const INF1_ENA_QUEUES_PER_INTERFACE: i32 = 32;

/// The ENA queues each interface of the first generation Trainium family's whole-host size is
/// given by default (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the full published count
/// of the adapter one of its network cards carries, which is what a guest holding whole cards is
/// handed.
const TRN1_ENA_QUEUES_PER_INTERFACE: i32 = 32;

/// "The network performance" that size publishes: the figure its eight network cards are given
/// together.
const TRN1_NETWORK_PERFORMANCE: &str = "800 Gigabit";

/// The bandwidth, in Gbps, ONE of those cards carries, sustained and reached alike — its share of
/// the host is dedicated.
const TRN1_CARD_GBPS: f64 = 100.0;

/// And the column ONE of those cards publishes for itself, which names what that CARD carries
/// rather than restating the instance's own.
const TRN1_CARD_PERFORMANCE: &str = "100 Gigabit";

/// The most network interfaces that size can have attached: five on each of its eight cards,
/// which is the figure the instance publishes and the cards spread between them.
const TRN1_MAXIMUM_NETWORK_INTERFACES: i32 = 40;

/// The size, in GB, of the one local NVMe device the family's narrow size carries, as the catalog
/// publishes it for that type.
const TRN1_NARROW_LOCAL_DEVICE_GB: i64 = 474;

/// The published hardware facts of the Neuron accelerated families' instance types, one row
/// per type.
pub(super) static NEURON_ACCELERATED_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // Inf1 — inference accelerated on the 2nd generation Intel Xeon Scalable (Cascade Lake)
    // host at a sustained 2.5 GHz, carrying AWS Inferentia devices of 8 GiB, each with four
    // NeuronCores of the first version: one device up to the `2xlarge`, four on the `6xlarge`
    // and the host's whole sixteen on the size that holds it. Its memory is 2 GiB per vCPU
    // rather than the ratio the accelerated root would give, and its EBS figures are its rows
    // of "Amazon EBS optimized instance types" — the two narrowest sizes publish a baseline
    // they burst above, up to 4,750 Mbps and 20,000 IOPS, the narrowest publishing 4,000 of those
    // IOPS where the size beside it publishes 6,000 at the same bandwidth, and the bandwidth is
    // dedicated from
    // the `6xlarge` up, reaching 19,000 Mbps and 80,000 IOPS on the whole host. Its volumes,
    // its interfaces AND its accelerators all draw on one shared pool of attachments, so the
    // volume limit a size publishes is what its own devices leave of that pool: 26 where it
    // holds one accelerator, 23 where it holds four and 11 on the whole host's sixteen. Its
    // adapter
    // encrypts traffic between instances, the published list of the types that do naming the
    // family; an instance IS migrated to another host on a user-initiated reboot, while its
    // hardware generation carries no local PTP hardware clock; a Dedicated Host is offered for
    // the two sizes
    // that hold at least a quarter of one and not for the narrower two; and its cores are taken
    // one per processor socket of the two its host carries, so every size publishes the even
    // counts alone. Each of its interfaces is given the published queue count of the adapter its
    // host carries, which is the same at every size of the family — a count no size's vCPUs
    // produce — and the two narrowest sizes SUSTAIN one published figure under the ceiling their
    // column names, though one is twice the other's width.
    // The interfaces a size can attach and the private addresses each of them takes are the
    // published ones of the family's own row of the "IP addresses per network interface per
    // instance type" table rather than its step of the general ladder.
    PublishedInstanceTypeFacts::of("inf1.xlarge")
        .memory_gib(8)
        .cores_in_steps_of(2)
        .ebs(1_190, 4_000, 4_750, 20_000)
        .ebs_attachments(26)
        .ipv4_per_interface(10)
        .network("Up to 25 Gigabit")
        .network_bandwidth(INF1_NARROW_BASELINE_GBPS, INF1_BURST_GBPS)
        .ena_queues(INF1_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", INF1_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .encryption_in_transit(true)
        .host_features(true, false)
        .inference(1, "Inferentia", "AWS", 8_192)
        .neurons(1, "Inferentia", 4, 1, 8_192),
    PublishedInstanceTypeFacts::of("inf1.2xlarge")
        .memory_gib(16)
        .cores_in_steps_of(2)
        .ebs(1_190, 6_000, 4_750, 20_000)
        .ebs_attachments(26)
        .ipv4_per_interface(10)
        .network("Up to 25 Gigabit")
        .network_bandwidth(INF1_NARROW_BASELINE_GBPS, INF1_BURST_GBPS)
        .ena_queues(INF1_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", INF1_SUSTAINED_GHZ)
        .dedicated_hosts(false)
        .encryption_in_transit(true)
        .host_features(true, false)
        .inference(1, "Inferentia", "AWS", 8_192)
        .neurons(1, "Inferentia", 4, 1, 8_192),
    PublishedInstanceTypeFacts::of("inf1.6xlarge")
        .memory_gib(48)
        .cores_in_steps_of(2)
        .ebs(4_750, 20_000, 4_750, 20_000)
        .ebs_attachments(23)
        .network("25 Gigabit")
        .ena_queues(INF1_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", INF1_SUSTAINED_GHZ)
        .encryption_in_transit(true)
        .host_features(true, false)
        .inference(4, "Inferentia", "AWS", 8_192)
        .neurons(4, "Inferentia", 4, 1, 8_192),
    PublishedInstanceTypeFacts::of("inf1.24xlarge")
        .memory_gib(192)
        .cores_in_steps_of(2)
        .ebs(19_000, 80_000, 19_000, 80_000)
        .ebs_attachments(11)
        .interfaces(11)
        .ipv4_per_interface(30)
        .network("100 Gigabit")
        .ena_queues(INF1_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", INF1_SUSTAINED_GHZ)
        .encryption_in_transit(true)
        .host_features(true, false)
        .inference(16, "Inferentia", "AWS", 8_192)
        .neurons(16, "Inferentia", 4, 1, 8_192),
    // Inf2 — inference accelerated on a 3rd generation AMD EPYC host at a sustained 3.6 GHz,
    // carrying AWS Inferentia2 devices of 32 GiB, each with two NeuronCores of the second
    // version: one device up to the `8xlarge`, six on the `24xlarge` and the host's whole
    // twelve on the size that holds it — a count the size multiplier does not give, since two
    // sizes of the ladder hold the same single device. Its EBS figures are its rows of "Amazon
    // EBS optimized instance types": the narrowest size publishes a baseline it bursts above,
    // up to 10,000 Mbps and 40,000 IOPS, and the bandwidth is dedicated from the `8xlarge` up,
    // reaching 60,000 Mbps and 240,000 IOPS on the whole host. Its network figures are the
    // size's share of a host that carries 100 Gbps, which the two narrowest sizes burst above
    // their share up to 15 and 25 Gbps rather than to the ceiling every other family bursts to,
    // and each interface is given the queues its adapter publishes for the size: four and eight
    // on the two narrowest ones and sixteen on the two that hold at least half the host.
    // NO size of the family is offered an Elastic Fabric Adapter, its adapter encrypts traffic
    // between instances, and CloudWatch action based recovery is not offered on it at all. A
    // Dedicated Host carries the two sizes that hold at least half of one and not the two
    // narrower ones, which also publish one attachment fewer than the pool the derivation
    // counts, while those two wider ones publish 28 volumes of it. The core counts a caller may
    // configure are the published list of each size — the counts no step, floor or complex
    // describes ([`INF2_8XLARGE_VALID_CORES`]) — and the narrowest size takes its cores one at a
    // time.
    PublishedInstanceTypeFacts::of("inf2.xlarge")
        .ebs(1_250, 6_000, 10_000, 40_000)
        .ebs_attachments(26)
        .network_bandwidth(2.083, 15.0)
        .ena_queues(4)
        .efa(0)
        .processor("AMD", 3.6)
        .dedicated_hosts(false)
        .auto_recovery(false)
        .encryption_in_transit(true)
        .inference(1, "Inferentia2", "AWS", 32_768)
        .neurons(1, "Inferentia2", 2, 2, 32_768),
    PublishedInstanceTypeFacts::of("inf2.8xlarge")
        .valid_cores(INF2_8XLARGE_VALID_CORES)
        .ebs(10_000, 40_000, 10_000, 40_000)
        .ebs_attachments(26)
        .network_bandwidth(16.667, 25.0)
        .ena_queues(8)
        .efa(0)
        .processor("AMD", 3.6)
        .dedicated_hosts(false)
        .auto_recovery(false)
        .encryption_in_transit(true)
        .inference(1, "Inferentia2", "AWS", 32_768)
        .neurons(1, "Inferentia2", 2, 2, 32_768),
    PublishedInstanceTypeFacts::of("inf2.24xlarge")
        .valid_cores(INF2_24XLARGE_VALID_CORES)
        .ebs(30_000, 120_000, 30_000, 120_000)
        .ebs_attachments(INF2_WIDE_EBS_ATTACHMENTS)
        .network_bandwidth(50.0, 50.0)
        .ena_queues(INF2_WIDE_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .processor("AMD", 3.6)
        .auto_recovery(false)
        .encryption_in_transit(true)
        .inference(6, "Inferentia2", "AWS", 32_768)
        .neurons(6, "Inferentia2", 2, 2, 32_768),
    PublishedInstanceTypeFacts::of("inf2.48xlarge")
        .valid_cores(INF2_48XLARGE_VALID_CORES)
        .ebs(60_000, 240_000, 60_000, 240_000)
        .ebs_attachments(INF2_WIDE_EBS_ATTACHMENTS)
        .network_bandwidth(100.0, 100.0)
        .ena_queues(INF2_WIDE_ENA_QUEUES_PER_INTERFACE)
        .efa(0)
        .processor("AMD", 3.6)
        .auto_recovery(false)
        .encryption_in_transit(true)
        .inference(12, "Inferentia2", "AWS", 32_768)
        .neurons(12, "Inferentia2", 2, 2, 32_768),
    // Trn1 — training accelerated on the 3rd generation Intel Xeon Scalable (Ice Lake) host at
    // a sustained 3.5 GHz, carrying AWS Trainium devices of 32 GiB, each with two NeuronCores
    // of the second version: ONE device on the narrow size and the host's whole sixteen on the
    // size that holds it, which is 512 GiB of accelerator memory. The family publishes NO
    // Inference accelerator inventory of those devices, only the Neuron one.
    // Its EBS figures are the published 80,000 Mbps and 260,000 IOPS of the whole host and the
    // narrow size's sixteenth of both, which that size bursts above up to its published 20,000
    // Mbps ceiling; the whole-host size reports its host's entire attachment pool rather than
    // the pool less the devices it carries, the local devices of that size being the guest's
    // own hardware, while the narrow size publishes 25 volumes of that pool. The local store is
    // the published four 1,900 GB devices of the host and one
    // [`TRN1_NARROW_LOCAL_DEVICE_GB`] GB device on the narrow size. The network is the family's
    // own: the whole-host size's column names the [`TRN1_NETWORK_PERFORMANCE`] its eight cards
    // are given together, while ONE of those cards publishes the [`TRN1_CARD_PERFORMANCE`] it
    // carries itself, the interfaces the instance can attach
    // ([`TRN1_MAXIMUM_NETWORK_INTERFACES`]) are spread over the eight and each of them is handed
    // the full queue count of the adapter its card carries; that size holds eight Elastic Fabric
    // Adapters, while the narrow size
    // bursts up to 12.5 Gigabit on one card and is offered no adapter. Its adapter encrypts traffic between instances, the
    // published list of the types that do naming the family; its hardware generation offers
    // neither Nitro Enclaves, nor NitroTPM, nor the UEFI boot mode, nor reboot migration, nor a
    // local PTP hardware clock; its cores are taken two at a time; and a Capacity Block reserves
    // a whole accelerated host, so only the size that holds one is offered that usage class.
    //
    // AWS publishes the family as a PREVIOUS generation one, a later generation of the same
    // training family having taken its place — a fact of the family rather than of the generation
    // number its name carries — so both of its sizes report that. What the answer does NOT change
    // is the hardware beside it: these types are still offered on a Dedicated Host and their
    // volumes can still be encrypted, both of which a family's place in its ladder would otherwise
    // be read for.
    PublishedInstanceTypeFacts::of("trn1.2xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs_encryption(true)
        .cores_in_steps_of(2)
        .ebs(5_000, 16_250, 20_000, 65_000)
        .ebs_attachments(25)
        .instance_store(1, TRN1_NARROW_LOCAL_DEVICE_GB)
        .network_bandwidth(3.125, 12.5)
        .processor("Intel", 3.5)
        .usage_classes(ON_DEMAND_AND_SPOT_USAGE_CLASSES)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .encryption_in_transit(true)
        .nitro_enclaves(false)
        .nitro_tpm(false)
        .host_features(false, false)
        .neurons(
            1,
            TRAINIUM_DEVICE.0,
            TRAINIUM_DEVICE.1,
            TRAINIUM_DEVICE.2,
            TRAINIUM_DEVICE.3,
        ),
    PublishedInstanceTypeFacts::of("trn1.32xlarge")
        .previous_generation()
        .dedicated_hosts(true)
        .ebs_encryption(true)
        .cores_in_steps_of(2)
        .ebs(80_000, 260_000, 80_000, 260_000)
        .ebs_attachments(28)
        .instance_store(4, 1_900)
        .network(TRN1_NETWORK_PERFORMANCE)
        .network_bandwidth(TRN1_CARD_GBPS, TRN1_CARD_GBPS)
        .network_card(TRN1_CARD_PERFORMANCE)
        .ena_queues(TRN1_ENA_QUEUES_PER_INTERFACE)
        .interfaces(TRN1_MAXIMUM_NETWORK_INTERFACES)
        .efa(8)
        .processor("Intel", 3.5)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .encryption_in_transit(true)
        .nitro_enclaves(false)
        .nitro_tpm(false)
        .host_features(false, false)
        .neurons(
            16,
            TRAINIUM_DEVICE.0,
            TRAINIUM_DEVICE.1,
            TRAINIUM_DEVICE.2,
            TRAINIUM_DEVICE.3,
        ),
];
