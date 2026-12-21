// SPDX-License-Identifier: CC0-1.0

//! The per-type hardware facts `DescribeInstanceTypes` serves for the graphics families whose
//! rows this change records, and for the sizes that hold a FRACTION of an accelerator, driven
//! over the wire the service speaks through the shared `super::ec2_query` harness.
//!
//! The rule under test: EVERY MEMBER OF `InstanceTypeInfo` THAT IS NOT A FUNCTION OF THE TYPE'S
//! NAME IS THE FIGURE AWS PUBLISHES FOR THAT TYPE, carried as that type's own row of the
//! catalog — its accelerators and the fraction of a device each of them is, its local devices,
//! its network column and per-card figures, the core counts it can be configured with, the
//! megabytes of its sustained EBS bandwidth and its capability flags. A family the catalog holds
//! no row for is described with no accelerator at all, which is why a row for every accelerated
//! family is what makes the report of one possible.
//!
//! Each table spans what the rule generalises over — the family, the place of a size on its
//! ladder, the fraction of a device a size holds against the whole devices another holds, and
//! the member being read — so no row of a table is the specification.

use super::ec2_query::{
    self, described_instance_type, instance_type_member_number, reported_instance_type_list,
    reported_instance_type_member, required_instance_type_member,
};

/// The Region the catalog is read for; every row below is published the same in each.
const REGION: &str = "us-west-2";

/// The member path of one member of the type's FIRST network card.
fn card(member: &str) -> Vec<String> {
    vec![
        "networkInfo".to_string(),
        "networkCards".to_string(),
        "item".to_string(),
        member.to_string(),
    ]
}

/// That path as the harness takes it.
fn path_of(path: &[String]) -> Vec<&str> {
    path.iter().map(String::as_str).collect()
}

/// The accelerator inventory of one instance type: what `GpuInfo` reports for it.
struct Accelerator {
    case: &'static str,
    instance_type: &'static str,
    /// `GpuDeviceInfo$Count` — the WHOLE devices the instance carries, zero where it holds a
    /// fraction of one.
    count: &'static str,
    /// `$LogicalGpuCount` — the devices it is presented.
    logical_count: &'static str,
    /// `$GpuPartitionSize` — the fraction of a device each of those is.
    partition_size: f64,
    /// `$MemoryInfo$SizeInMiB` — the memory of ONE of them.
    memory_mib: &'static str,
    /// `GpuInfo$TotalGpuMemoryInMiB` — the memory of the devices the instance holds.
    total_memory_mib: &'static str,
}

/// Rule: an instance that holds a FRACTION of an accelerator holds no whole one, so it reports
/// a count of zero, the one logical device it is presented, the fraction that device is and the
/// memory of that fraction — and the instance's total accelerator memory is the memory of the
/// devices it HOLDS, which for a type that holds whole devices is its count of them.
///
/// The rows differ along the fraction (an eighth, a quarter, a half and a whole device), along
/// the family (the fractional graphics family, its memory-rich twin, the whole-device family on
/// the same host, and two generations of whole-device families beside them) and along the device
/// (three accelerators of different memory), so neither the fraction nor the total is read off
/// one row.
#[tokio::test]
async fn an_accelerator_fraction_is_reported_as_the_fraction_it_is() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [Accelerator; 8] = [
        Accelerator {
            case: "the narrowest fractional graphics size, an eighth of a device",
            instance_type: "g6f.large",
            count: "0",
            logical_count: "1",
            partition_size: 0.125,
            memory_mib: "2861",
            total_memory_mib: "2861",
        },
        Accelerator {
            case: "the size of that family given a quarter of one",
            instance_type: "g6f.2xlarge",
            count: "0",
            logical_count: "1",
            partition_size: 0.25,
            memory_mib: "5722",
            total_memory_mib: "5722",
        },
        Accelerator {
            case: "the widest size of it, given half a device",
            instance_type: "g6f.4xlarge",
            count: "0",
            logical_count: "1",
            partition_size: 0.5,
            memory_mib: "11444",
            total_memory_mib: "11444",
        },
        Accelerator {
            case: "the memory-rich fractional size on the same host, also half a device",
            instance_type: "gr6f.4xlarge",
            count: "0",
            logical_count: "1",
            partition_size: 0.5,
            memory_mib: "11444",
            total_memory_mib: "11444",
        },
        Accelerator {
            case: "the whole-device size of that family, which holds one",
            instance_type: "gr6.4xlarge",
            count: "1",
            logical_count: "1",
            partition_size: 1.0,
            memory_mib: "22888",
            total_memory_mib: "22888",
        },
        Accelerator {
            case: "the size of the plain graphics family that holds four whole devices",
            instance_type: "g6.12xlarge",
            count: "4",
            logical_count: "4",
            partition_size: 1.0,
            memory_mib: "22888",
            total_memory_mib: "91552",
        },
        Accelerator {
            case: "a fourth generation graphics size, whose device is the smaller one",
            instance_type: "g4dn.12xlarge",
            count: "4",
            logical_count: "4",
            partition_size: 1.0,
            memory_mib: "16384",
            total_memory_mib: "65536",
        },
        Accelerator {
            case: "a seventh generation `e` size, whose device is the widest of them",
            instance_type: "g7e.12xlarge",
            count: "4",
            logical_count: "4",
            partition_size: 1.0,
            memory_mib: "98304",
            total_memory_mib: "393216",
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        for (path, expected) in [
            (vec!["gpuInfo", "gpus", "item", "count"], row.count),
            (
                vec!["gpuInfo", "gpus", "item", "logicalGpuCount"],
                row.logical_count,
            ),
            (
                vec!["gpuInfo", "gpus", "item", "memoryInfo", "sizeInMiB"],
                row.memory_mib,
            ),
            (
                vec!["gpuInfo", "totalGpuMemoryInMiB"],
                row.total_memory_mib,
            ),
        ] {
            let got = required_instance_type_member(case, &body, &path);
            assert_eq!(
                got,
                expected,
                "case {case:?}: expected {} to report {} {expected:?}, got {got:?}",
                row.instance_type,
                path.join("/")
            );
        }
        let fraction = instance_type_member_number(
            case,
            &body,
            &["gpuInfo", "gpus", "item", "gpuPartitionSize"],
        );
        assert!(
            (fraction - row.partition_size).abs() < 0.000_01,
            "case {case:?}: expected {} to report gpuPartitionSize {}, got {fraction}",
            row.instance_type,
            row.partition_size
        );
    }
}

/// One published member of one accelerated type.
struct PublishedMember {
    case: &'static str,
    instance_type: &'static str,
    path: &'static [&'static str],
    /// The text the member carries, or `None` where the type publishes no such figure.
    expected: Option<&'static str>,
}

/// Rule: the accelerator a family carries, its local devices and its platform flags are
/// published per instance type, so a family the catalog holds a row for reports them and none of
/// them is a function of the size multiplier in the name.
///
/// The rows differ along the family (three graphics generations), along the place of the size on
/// its ladder (the narrowest size, a size that holds a quarter of its host's accelerators and the
/// bare metal size that holds the whole host) and along the member: the device's name, the local
/// store, the vCPUs of the bare metal size, the two flags an accelerated family with a local
/// store is NOT offered, the processor's sustained frequency and the queues one interface is
/// given.
#[tokio::test]
async fn an_accelerated_family_reports_the_facts_published_for_it() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [PublishedMember; 14] = [
        PublishedMember {
            case: "the fourth generation graphics device",
            instance_type: "g4dn.xlarge",
            path: &["gpuInfo", "gpus", "item", "name"],
            expected: Some("T4"),
        },
        PublishedMember {
            case: "its local store, which is the type's own device",
            instance_type: "g4dn.xlarge",
            path: &["instanceStorageInfo", "totalSizeInGB"],
            expected: Some("125"),
        },
        PublishedMember {
            case: "CloudWatch action based recovery, which a local store denies the type",
            instance_type: "g4dn.xlarge",
            path: &["autoRecoverySupported"],
            expected: Some("false"),
        },
        PublishedMember {
            case: "the virtual trusted platform module, from a later hardware generation",
            instance_type: "g4dn.xlarge",
            path: &["nitroTpmSupport"],
            expected: Some("unsupported"),
        },
        PublishedMember {
            case: "On-Demand hibernation, offered on no size of the family",
            instance_type: "g4dn.2xlarge",
            path: &["hibernationSupported"],
            expected: Some("false"),
        },
        PublishedMember {
            case: "the vCPUs of the bare metal size, which are the whole host's",
            instance_type: "g4dn.metal",
            path: &["vCpuInfo", "defaultVCpus"],
            expected: Some("96"),
        },
        PublishedMember {
            case: "and that host's eight accelerators",
            instance_type: "g4dn.metal",
            path: &["gpuInfo", "gpus", "item", "count"],
            expected: Some("8"),
        },
        PublishedMember {
            case: "the seventh generation `e` device",
            instance_type: "g7e.8xlarge",
            path: &["gpuInfo", "gpus", "item", "name"],
            expected: Some("RTX PRO Server 6000"),
        },
        PublishedMember {
            case: "its volumes, attached to EBS hardware of the type's own",
            instance_type: "g7e.8xlarge",
            path: &["ebsInfo", "attachmentLimitType"],
            expected: Some("dedicated"),
        },
        PublishedMember {
            case: "and the volumes that hardware holds",
            instance_type: "g7e.8xlarge",
            path: &["ebsInfo", "maximumEbsAttachments"],
            expected: Some("32"),
        },
        PublishedMember {
            case: "the fractional family's volumes, also on hardware of its own",
            instance_type: "g6f.xlarge",
            path: &["ebsInfo", "attachmentLimitType"],
            expected: Some("dedicated"),
        },
        PublishedMember {
            case: "the fourth generation family's processor frequency",
            instance_type: "g4dn.4xlarge",
            path: &["processorInfo", "sustainedClockSpeedInGhz"],
            expected: Some("2.5"),
        },
        PublishedMember {
            case: "the frequency of the host the fractional sizes are carved out of",
            instance_type: "gr6f.4xlarge",
            path: &["processorInfo", "sustainedClockSpeedInGhz"],
            expected: Some("3.4"),
        },
        PublishedMember {
            case: "an accelerated family is offered no Elastic Fabric Adapter at its narrowest",
            instance_type: "g4dn.xlarge",
            path: &["networkInfo", "efaSupported"],
            expected: Some("false"),
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let got = reported_instance_type_member(case, &body, row.path);
        assert_eq!(
            got.as_deref(),
            row.expected,
            "case {case:?}: expected {} to report {} {:?}, got {got:?}",
            row.instance_type,
            row.path.join("/"),
            row.expected
        );
    }
}

/// Rule: the figures of a network card — the queues an interface is given by default, the queues
/// the card holds, the ceiling one interface may be given and the interfaces the card takes
/// beyond the published ones — and the column the card carries are published per instance type,
/// so none of them follows from the size.
///
/// The rows differ along the family (three graphics generations), along the share of the host a
/// size holds (a quarter of a card, half of one, a whole one) and along the member, and include
/// the members a type's row publishes NO figure for, which stay absent.
#[tokio::test]
async fn card_figures_of_a_graphics_type_are_its_published_ones() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [PublishedMember; 9] = [
        PublishedMember {
            case: "the queues the fourth generation family's adapter gives an interface",
            instance_type: "g4dn.xlarge",
            path: &["defaultEnaQueueCountPerInterface"],
            expected: Some("32"),
        },
        PublishedMember {
            case: "the same count at a size eight times its width",
            instance_type: "g4dn.8xlarge",
            path: &["defaultEnaQueueCountPerInterface"],
            expected: Some("32"),
        },
        PublishedMember {
            case: "a size holding half the sixth generation accelerated host, given half a card",
            instance_type: "g6.24xlarge",
            path: &["defaultEnaQueueCountPerInterface"],
            expected: Some("16"),
        },
        PublishedMember {
            case: "the size holding the whole of that host, given the whole card",
            instance_type: "g6.48xlarge",
            path: &["defaultEnaQueueCountPerInterface"],
            expected: Some("32"),
        },
        PublishedMember {
            case: "the queues the recorded seventh generation card holds",
            instance_type: "g7.8xlarge",
            path: &["maximumEnaQueueCount"],
            expected: Some("80"),
        },
        PublishedMember {
            case: "and the ceiling one of its interfaces may be given",
            instance_type: "g7.8xlarge",
            path: &["maximumEnaQueueCountPerInterface"],
            expected: Some("32"),
        },
        PublishedMember {
            case: "the interfaces that card takes beyond the published ones: none at all",
            instance_type: "g7.8xlarge",
            path: &["additionalFlexibleNetworkInterfaces"],
            expected: Some("0"),
        },
        PublishedMember {
            case: "a size of that family whose row publishes no queue total",
            instance_type: "g7.2xlarge",
            path: &["maximumEnaQueueCount"],
            expected: None,
        },
        PublishedMember {
            case: "the column one card of the whole-host seventh generation size carries",
            instance_type: "g7.48xlarge",
            path: &["networkPerformance"],
            expected: Some("300 Gigabit"),
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let path = card(row.path[0]);
        let got = reported_instance_type_member(case, &body, &path_of(&path));
        assert_eq!(
            got.as_deref(),
            row.expected,
            "case {case:?}: expected the card of {} to report {} {:?}, got {got:?}",
            row.instance_type,
            row.path[0],
            row.expected
        );
    }
}

/// What one graphics type publishes about its network: the instance's column, the card's figures
/// and the interfaces and addresses it takes.
struct NetworkRow {
    case: &'static str,
    instance_type: &'static str,
    performance: &'static str,
    baseline_gbps: f64,
    peak_gbps: f64,
    interfaces: &'static str,
    addresses_per_interface: &'static str,
}

/// Rule: the network column of a type is the published one, and what it SUSTAINS under an
/// `Up to` ceiling is the published figure of that type rather than the share its vCPUs count
/// off its host; the interfaces it takes and the addresses each of them holds are published per
/// type too, and an interface takes as many IPv6 addresses as private IPv4 ones.
///
/// The rows differ along the family and along the place of the size on its ladder: a size that
/// bursts above what it sustains, the recorded size whose share is dedicated, and a fractional
/// size that publishes the column of the width it is carved from.
#[tokio::test]
async fn the_network_column_of_a_graphics_type_is_its_published_one() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [NetworkRow; 4] = [
        NetworkRow {
            case: "the quarter-host sixth generation size, which sustains ten of its 25",
            instance_type: "g6.4xlarge",
            performance: "Up to 25 Gigabit",
            baseline_gbps: 10.0,
            peak_gbps: 25.0,
            interfaces: "8",
            addresses_per_interface: "30",
        },
        NetworkRow {
            case: "the fractional size carved from that same width",
            instance_type: "g6f.4xlarge",
            performance: "Up to 25 Gigabit",
            baseline_gbps: 10.0,
            peak_gbps: 25.0,
            interfaces: "8",
            addresses_per_interface: "30",
        },
        NetworkRow {
            case: "the memory-rich fractional size, published with the same column",
            instance_type: "gr6f.4xlarge",
            performance: "Up to 25 Gigabit",
            baseline_gbps: 10.0,
            peak_gbps: 25.0,
            interfaces: "8",
            addresses_per_interface: "30",
        },
        NetworkRow {
            case: "the recorded seventh generation size, whose share is dedicated",
            instance_type: "g7.8xlarge",
            performance: "100 Gigabit",
            baseline_gbps: 100.0,
            peak_gbps: 100.0,
            interfaces: "10",
            addresses_per_interface: "64",
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        for (path, expected) in [
            (
                vec!["networkInfo", "networkPerformance"],
                row.performance,
            ),
            (
                vec!["networkInfo", "maximumNetworkInterfaces"],
                row.interfaces,
            ),
            (
                vec!["networkInfo", "ipv4AddressesPerInterface"],
                row.addresses_per_interface,
            ),
            (
                vec!["networkInfo", "ipv6AddressesPerInterface"],
                row.addresses_per_interface,
            ),
        ] {
            let got = required_instance_type_member(case, &body, &path);
            assert_eq!(
                got,
                expected,
                "case {case:?}: expected {} to report {} {expected:?}, got {got:?}",
                row.instance_type,
                path.join("/")
            );
        }
        for (member, expected) in [
            ("baselineBandwidthInGbps", row.baseline_gbps),
            ("peakBandwidthInGbps", row.peak_gbps),
        ] {
            let path = card(member);
            let actual = instance_type_member_number(case, &body, &path_of(&path));
            assert!(
                (actual - expected).abs() < 0.000_5,
                "case {case:?}: expected the card of {} to report {member} {expected}, got \
                 {actual}",
                row.instance_type
            );
        }
    }
}

/// Rule: the local instance store of a type is the devices published for it — how many and how
/// big — so the total is the devices the type carries and not a ratio of its size.
#[tokio::test]
async fn the_local_store_of_a_graphics_type_is_its_published_devices() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, &str, &str); 4] = [
        (
            "the recorded seventh generation size's single device",
            "g7.8xlarge",
            "930",
            "930",
        ),
        (
            "the size of that family a quarter of the host wide",
            "g7.12xlarge",
            "1900",
            "1900",
        ),
        (
            "the bare metal fourth generation size, which carries both host devices",
            "g4dn.metal",
            "900",
            "1800",
        ),
        (
            "a fractional size, whose device is the type's own",
            "g6f.2xlarge",
            "450",
            "450",
        ),
    ];

    for (case, instance_type, device_gb, total_gb) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (path, expected) in [
            (
                vec!["instanceStorageInfo", "disks", "item", "sizeInGB"],
                device_gb,
            ),
            (vec!["instanceStorageInfo", "totalSizeInGB"], total_gb),
        ] {
            let got = required_instance_type_member(case, &body, &path);
            assert_eq!(
                got,
                expected,
                "case {case:?}: expected {instance_type} to report {} {expected:?}, got {got:?}",
                path.join("/")
            );
        }
    }
}

/// Rule: the workload types an accelerator is published for are the list of the type's own row,
/// in the order AWS writes it — a fraction of a graphics device publishes the graphics workload
/// alone, where a whole device of the same silicon publishes the machine learning one beside it.
#[tokio::test]
async fn the_workloads_of_an_accelerator_are_its_published_list() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, Vec<&str>); 4] = [
        (
            "the narrowest whole-device sixth generation size",
            "g6.xlarge",
            vec!["ml-ai", "graphics"],
        ),
        (
            "the size of that family that holds the whole host",
            "g6.48xlarge",
            vec!["ml-ai", "graphics"],
        ),
        (
            "a fraction of that same device",
            "g6f.2xlarge",
            vec!["graphics"],
        ),
        (
            "the memory-rich fraction of it",
            "gr6f.4xlarge",
            vec!["graphics"],
        ),
    ];

    for (case, instance_type, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let workloads =
            reported_instance_type_list(case, &body, &["gpuInfo", "gpus", "item", "workloadSet"]);
        let expected: Vec<String> = expected.iter().map(|entry| entry.to_string()).collect();
        assert_eq!(
            workloads, expected,
            "case {case:?}: expected {instance_type} to publish workloadSet {expected:?}, got \
             {workloads:?}"
        );
    }
}

/// Rule: the core counts a type can be configured with (`VCpuInfo$ValidCores`) are the whole
/// list AWS publishes for that type — every count its hardware enables, in the step it enables
/// them in — so a size that enables them a group at a time reports that whole list and never the
/// single count of its default.
///
/// The rows differ along the family (the compute optimized AMD EPYC family and the sixth
/// generation graphics one), along the width (five of the AMD family's own, two of them wider
/// than one processor) and along the shape of the list: every count up to a complex and then the
/// complexes, the pairs of a two-socket size, and the multiples of the slice a half-host
/// accelerated size enables.
#[tokio::test]
async fn valid_cores_are_the_whole_published_list_of_the_type() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, Vec<&str>); 6] = [
        (
            "the AMD compute size whose cores are enabled one at a time up to its own",
            "c6a.4xlarge",
            vec!["1", "2", "3", "4", "5", "6", "7", "8"],
        ),
        (
            "the size of that family a compute complex wide",
            "c6a.12xlarge",
            vec!["1", "2", "3", "4", "5", "6", "7", "8", "16", "24"],
        ),
        (
            "the size whose cores are half of one processor's and then all of them",
            "c6a.16xlarge",
            vec!["4", "6", "8", "10", "12", "14", "16", "32"],
        ),
        (
            "the size that holds a whole processor",
            "c6a.24xlarge",
            vec!["4", "6", "8", "10", "12", "14", "16", "32", "48"],
        ),
        (
            "the size that holds both of the host's processors",
            "c6a.48xlarge",
            vec!["8", "12", "16", "20", "24", "28", "32", "64", "96"],
        ),
        (
            "the half-host graphics size, whose cores are enabled a slice at a time",
            "g6.24xlarge",
            vec!["6", "12", "18", "24", "30", "36", "42", "48"],
        ),
    ];

    for (case, instance_type, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let cores = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        assert_eq!(
            cores, expected,
            "case {case:?}: expected {instance_type} to publish validCores {expected:?}, got \
             {cores:?}"
        );
    }
}

/// Rule: the megabytes of a type's sustained EBS bandwidth are the published MB/s column of its
/// row, which is the eighth of a bandwidth that can carry a FRACTION the integer Mbps member
/// cannot hold — so the two members need not divide into each other exactly.
///
/// The rows are the Graviton3 compute size whose published megabytes carry four decimal places,
/// the size beside it whose column is a whole number, and a dense NVMe size whose sustained
/// figure carries a tenth of an Mbps: the first row is the point of the rule.
#[tokio::test]
async fn the_published_megabytes_of_a_sustained_bandwidth_are_the_rows_own() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, &str, f64); 3] = [
        (
            "the Graviton3 compute size whose megabytes carry four decimal places",
            "c7g.xlarge",
            "1250",
            156.250_4,
        ),
        (
            "the size beside it, whose column is a whole number of megabytes",
            "c7g.2xlarge",
            "2500",
            312.5,
        ),
        (
            "a dense NVMe size, whose sustained figure carries a tenth of an Mbps",
            "i3en.xlarge",
            "1153",
            144.2,
        ),
    ];

    for (case, instance_type, mbps, megabytes) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = required_instance_type_member(
            case,
            &body,
            &["ebsInfo", "ebsOptimizedInfo", "baselineBandwidthInMbps"],
        );
        assert_eq!(
            reported, mbps,
            "case {case:?}: expected {instance_type} to report baselineBandwidthInMbps \
             {mbps:?}, got {reported:?}"
        );
        let actual = instance_type_member_number(
            case,
            &body,
            &["ebsInfo", "ebsOptimizedInfo", "baselineThroughputInMBps"],
        );
        assert!(
            (actual - megabytes).abs() < 0.000_01,
            "case {case:?}: expected {instance_type} to report baselineThroughputInMBps \
             {megabytes}, got {actual}"
        );
    }
}

/// Rule: whether a type is offered on a Dedicated Host is the published answer for that TYPE, so
/// two sizes of one accelerated family answer differently where AWS allocates a host at one width
/// and not at the other.
#[tokio::test]
async fn dedicated_host_support_is_the_answer_published_for_the_type() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, &str); 4] = [
        (
            "the size that holds half the sixth generation accelerated host",
            "g6.24xlarge",
            "true",
        ),
        (
            "the size that holds the whole of it",
            "g6.48xlarge",
            "true",
        ),
        (
            "a narrower size of that family, which no host is allocated at",
            "g6.8xlarge",
            "false",
        ),
        (
            "a fractional size of the same host",
            "g6f.4xlarge",
            "false",
        ),
    ];

    for (case, instance_type, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let got = required_instance_type_member(case, &body, &["dedicatedHostsSupported"]);
        assert_eq!(
            got, expected,
            "case {case:?}: expected {instance_type} to report dedicatedHostsSupported \
             {expected:?}, got {got:?}"
        );
    }
}
