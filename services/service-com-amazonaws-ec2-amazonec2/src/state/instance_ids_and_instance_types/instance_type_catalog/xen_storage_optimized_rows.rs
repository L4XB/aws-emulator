// SPDX-License-Identifier: CC0-1.0

//! The published rows of the two storage optimized families on the Xen hypervisor, read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! Two families whose local devices ARE the family: the dense HDD one, whose magnetic devices
//! are 2 TB each at every size, and the older SSD one, whose devices are 800 GB each. Neither
//! geometry follows from the size: the store of a size is a WHOLE number of the family's own
//! device, so the count grows with the size while the device itself does not change, which is
//! what makes the total the product of the two rather than a figure split into equal parts.
//!
//! What else these two publish that no name yields: their EBS-optimized mode and the fixed
//! figures that mode carries — a pre-Nitro type has one figure rather than a baseline it bursts
//! above, which is why each row's maximum IS its baseline — the volume limit of 40 their
//! hypervisor allows, shared with their interfaces and devices, their network performance as
//! the published column writes it (the older family's "Moderate" and "High" being text rather
//! than a figure at all) beside the two Gbps figures behind that column, the queues one
//! interface of their adapter is given, their processors' sustained frequencies, and whether the
//! packets of a session may be copied under their guest — which AWS answers per family and not
//! per hypervisor: the dense HDD one publishes Traffic Mirroring as supported and the older SSD
//! one does not. The widest size of each carries the
//! cores of TWO processor sockets, taken one per socket, so its published core counts go up in
//! twos.
//!
//! The dense HDD family's store is ENCRYPTED with a key the host holds, which its row publishes
//! apart from the device model: the devices are magnetic rather than NVMe, and the store is
//! encrypted all the same. The older SSD family is offered on a Dedicated Host, is offered
//! every placement group strategy, supports Amazon EBS encryption, and its AMIs are HVM ones
//! alone while their root device may still be its instance store — the root device types its
//! rows publish.
//!
//! The figures come from each family's own instance-type specification page, the "Amazon EBS
//! optimized instance types" table (the four EBS figures per size, the recorded `8xlarge` row of
//! the dense family and `4xlarge` row of the older one being the ones those ladders are read
//! from), "Instance volume limits" and the "IP addresses per network interface per instance
//! type" table.

use super::*;

/// The sustained all-core frequency, in GHz, of the Broadwell part the dense HDD family runs on.
const DENSE_HDD_SUSTAINED_GHZ: f64 = 2.3;

/// The sustained all-core frequency, in GHz, of the Ivy Bridge part the older SSD storage
/// family runs on.
const SSD_STORAGE_SUSTAINED_GHZ: f64 = 2.5;

/// The EBS volumes a size of either family holds attached: the limit its hypervisor allows,
/// shared with the interfaces and the local devices.
const XEN_STORAGE_EBS_ATTACHMENTS: i32 = 40;

/// The `EbsOptimizedSupport` of a family whose EBS-optimized mode is always on.
const EBS_OPTIMIZED_BY_DEFAULT: &str = "default";

/// The `EbsOptimizedSupport` of a family whose EBS-optimized mode is an option of the launch.
const EBS_OPTIMIZED_ON_REQUEST: &str = "supported";

/// The ENA queues one interface of the dense HDD family is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): a figure of the adapter its hardware
/// carries, the same at every size of it.
const DENSE_HDD_ENA_QUEUES_PER_INTERFACE: i32 = 8;

/// The bandwidth, in Gbps, a size of that family below the host's dedicated share can REACH:
/// the ceiling the `Up to` of such a size's published column names, whatever share of the host
/// it sustains under it.
const DENSE_HDD_BURST_GBPS: f64 = 10.0;

/// The same figure for the older SSD family, whose column carries words rather than a figure:
/// the ceiling its `4xlarge` reaches, which is the whole bandwidth of its host.
const SSD_STORAGE_BURST_GBPS: f64 = 10.0;

/// The ceiling the NARROWEST size of that family reaches: a published figure of its own, well
/// below the host adapter's, as the narrow sizes of the other pre-Nitro families publish theirs.
const SSD_STORAGE_XLARGE_PEAK_GBPS: f64 = 2.8;

/// The ENA queues one interface of the older SSD family is given by default: a figure of the
/// adapter its hardware carries, the same at every size of it.
const SSD_STORAGE_ENA_QUEUES_PER_INTERFACE: i32 = 8;

/// The published hardware facts of the two Xen storage optimized families' instance types, one
/// row per type.
pub(super) static XEN_STORAGE_OPTIMIZED_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // The dense HDD storage family: 2 TB magnetic devices, one per 8 vCPUs, and EBS figures of
    // 875 Mbps and 5,000 IOPS per 4 vCPUs that the mode carries whether or not the launch asks
    // for it — except at the narrowest size, whose published IOPS figure is its own.
    //
    // Its published network figures are the family's own: a size below the host's dedicated
    // share sustains its published baseline and bursts to the ceiling its column names, the
    // `8xlarge` holds a dedicated 12 Gigabit rather than the round figure its column writes, and
    // the size that IS the host carries the host's whole 25. Each interface of its adapter is
    // given [`DENSE_HDD_ENA_QUEUES_PER_INTERFACE`] queues, whatever the size, and the packets of
    // a session may be copied under the guest of every size of it.
    PublishedInstanceTypeFacts::of("h1.2xlarge")
        .ebs_optimized(EBS_OPTIMIZED_BY_DEFAULT)
        .ebs(1_750, 12_000, 1_750, 12_000)
        .shared_ebs_attachments(XEN_STORAGE_EBS_ATTACHMENTS)
        .instance_store(1, 2_000)
        .instance_store_encryption(true)
        .network("Up to 10 Gigabit")
        .network_bandwidth(2.5, DENSE_HDD_BURST_GBPS)
        .ena_queues(DENSE_HDD_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", DENSE_HDD_SUSTAINED_GHZ)
        .traffic_mirroring(true),
    PublishedInstanceTypeFacts::of("h1.4xlarge")
        .ebs_optimized(EBS_OPTIMIZED_BY_DEFAULT)
        .ebs(3_500, 20_000, 3_500, 20_000)
        .shared_ebs_attachments(XEN_STORAGE_EBS_ATTACHMENTS)
        .instance_store(2, 2_000)
        .instance_store_encryption(true)
        .network("Up to 10 Gigabit")
        .network_bandwidth(5.0, DENSE_HDD_BURST_GBPS)
        .ena_queues(DENSE_HDD_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", DENSE_HDD_SUSTAINED_GHZ)
        .traffic_mirroring(true),
    PublishedInstanceTypeFacts::of("h1.8xlarge")
        .ebs_optimized(EBS_OPTIMIZED_BY_DEFAULT)
        .ebs(7_000, 40_000, 7_000, 40_000)
        .shared_ebs_attachments(XEN_STORAGE_EBS_ATTACHMENTS)
        .instance_store(4, 2_000)
        .instance_store_encryption(true)
        .network("10 Gigabit")
        // The size that holds HALF the host publishes a dedicated 12 Gigabit, sustained and
        // reached alike, rather than the round figure the column beside it writes.
        .network_bandwidth(12.0, 12.0)
        .ena_queues(DENSE_HDD_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", DENSE_HDD_SUSTAINED_GHZ)
        .traffic_mirroring(true),
    PublishedInstanceTypeFacts::of("h1.16xlarge")
        .cores_in_steps_of(2)
        .ebs_optimized(EBS_OPTIMIZED_BY_DEFAULT)
        .ebs(14_000, 80_000, 14_000, 80_000)
        .shared_ebs_attachments(XEN_STORAGE_EBS_ATTACHMENTS)
        .instance_store(8, 2_000)
        .instance_store_encryption(true)
        .network("25 Gigabit")
        // The size that holds the whole host takes the interfaces its own row publishes rather
        // than the count its step of the size ladder gives, while the addresses one of them
        // takes are that step's.
        .interfaces(8)
        .ena_queues(DENSE_HDD_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", DENSE_HDD_SUSTAINED_GHZ)
        .traffic_mirroring(true),
    // The older SSD storage family: 800 GB devices, one per 4 vCPUs, EBS-optimized on request
    // at 500 Mbps and 4,000 IOPS per 4 vCPUs — and NOT at all on the size that holds the whole
    // host, which has no EBS-optimized mode and so no figures to publish.
    //
    // Its published network figures are the family's own, which the words its column carries
    // name no figure of: a published baseline per size, the two narrow sizes bursting to a
    // ceiling of their own and the `4xlarge` to the host's [`SSD_STORAGE_BURST_GBPS`], while the
    // size that IS the host carries that figure both ways. Each interface of its adapter is given
    // [`SSD_STORAGE_ENA_QUEUES_PER_INTERFACE`] queues at every size.
    PublishedInstanceTypeFacts::of("i2.xlarge")
        .ebs_optimized(EBS_OPTIMIZED_ON_REQUEST)
        .ebs(500, 4_000, 500, 4_000)
        .shared_ebs_attachments(XEN_STORAGE_EBS_ATTACHMENTS)
        .ebs_encryption(true)
        .instance_store(1, 800)
        .network("Moderate")
        .network_bandwidth(0.7, SSD_STORAGE_XLARGE_PEAK_GBPS)
        .ena_queues(SSD_STORAGE_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", SSD_STORAGE_SUSTAINED_GHZ)
        .dedicated_hosts(true)
        .placement_strategies(EVERY_PLACEMENT_STRATEGY)
        .root_devices(EBS_AND_INSTANCE_STORE_ROOT_DEVICES)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i2.2xlarge")
        .ebs_optimized(EBS_OPTIMIZED_ON_REQUEST)
        .ebs(1_000, 8_000, 1_000, 8_000)
        .shared_ebs_attachments(XEN_STORAGE_EBS_ATTACHMENTS)
        .ebs_encryption(true)
        .instance_store(2, 800)
        .network("High")
        .network_bandwidth(1.0, SSD_STORAGE_BURST_GBPS)
        .ena_queues(SSD_STORAGE_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", SSD_STORAGE_SUSTAINED_GHZ)
        .dedicated_hosts(true)
        .placement_strategies(EVERY_PLACEMENT_STRATEGY)
        .root_devices(EBS_AND_INSTANCE_STORE_ROOT_DEVICES)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i2.4xlarge")
        .ebs_optimized(EBS_OPTIMIZED_ON_REQUEST)
        .ebs(2_000, 16_000, 2_000, 16_000)
        .shared_ebs_attachments(XEN_STORAGE_EBS_ATTACHMENTS)
        .ebs_encryption(true)
        .instance_store(4, 800)
        .network("High")
        .network_bandwidth(2.0, SSD_STORAGE_BURST_GBPS)
        .ena_queues(SSD_STORAGE_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", SSD_STORAGE_SUSTAINED_GHZ)
        .dedicated_hosts(true)
        .placement_strategies(EVERY_PLACEMENT_STRATEGY)
        .root_devices(EBS_AND_INSTANCE_STORE_ROOT_DEVICES)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i2.8xlarge")
        .cores_in_steps_of(2)
        .shared_ebs_attachments(XEN_STORAGE_EBS_ATTACHMENTS)
        .ebs_encryption(true)
        .instance_store(8, 800)
        .network("10 Gigabit")
        .ena_queues(SSD_STORAGE_ENA_QUEUES_PER_INTERFACE)
        .processor("Intel", SSD_STORAGE_SUSTAINED_GHZ)
        .dedicated_hosts(true)
        .placement_strategies(EVERY_PLACEMENT_STRATEGY)
        .root_devices(EBS_AND_INSTANCE_STORE_ROOT_DEVICES)
        .traffic_mirroring(false),
];
