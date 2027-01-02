// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` reports for a family offered a FLEXIBLE share of its host, and
//! for the families carved out of ONE host, driven over the wire the service speaks (`ec2Query`,
//! an `application/x-www-form-urlencoded` POST answered with XML; README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! The rule under test: EVERY MEMBER OF A REPORTED INSTANCE TYPE IS THE FIGURE AWS PUBLISHES FOR
//! THAT TYPE, READ FROM THE CATALOG RATHER THAN COMPUTED FROM THE SIZE IN ITS NAME — AND TWO
//! TYPES BUILT ON ONE HOST PUBLISH ONE SET OF THAT HOST'S FIGURES. A type's EBS performance and
//! attachment limit, its network column and per-card bandwidth, its ENA queue counts, the core
//! counts it can be configured with and the capabilities it is offered are per-type facts; none
//! of them is a function of the size multiplier, and a `flex` size of a host is guaranteed HALF
//! of what its full-share sibling of the same size is while reaching the same ceiling.
//!
//! The rows below span what the rule generalises over rather than one family: the whole ladder
//! of a general purpose family offered a flexible share, the widest sizes of two eighth
//! generation families whose cores are enabled in groups, an FPGA accelerated size whose
//! published core counts are its own, a dense NVMe storage family whose dedicated rows are the
//! size's share of its host, and — for the one-host half of the rule — each of those families
//! beside the sibling carved out of the same hardware, including siblings this suite's families
//! are the only reason to compare. Each is a row among many, not the specification.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    described_instance_type, instance_type_member_number, owned, paired_core_counts_in_domains_of,
    reported_instance_type_list, reported_instance_type_member, required_instance_type_member,
    MEGABITS_PER_MEGABYTE,
};

/// The Region every call here is signed for; the catalog is the same in each.
const REGION: &str = "us-west-2";

/// How close two `MB/s` figures have to be to count as the same figure.
const THROUGHPUT_TOLERANCE: f64 = 0.001;

/// The body `DescribeInstanceTypes` answers for exactly one instance type.
async fn described(case: &str, router: &MultiServiceRouter, instance_type: &str) -> String {
    described_instance_type(case, router, REGION, instance_type).await
}

/// The member at `path` of the one reported type, as a whole number.
fn whole(case: &str, body: &str, path: &[&str]) -> i64 {
    instance_type_member_number(case, body, path) as i64
}

/// The member at `path` of the one reported type, as a number.
fn number(case: &str, body: &str, path: &[&str]) -> f64 {
    instance_type_member_number(case, body, path)
}

/// The `EbsOptimizedInfo` bandwidth, in Mbps, a type sustains.
fn ebs_baseline(case: &str, body: &str) -> i64 {
    whole(
        case,
        body,
        &["ebsInfo", "ebsOptimizedInfo", "baselineBandwidthInMbps"],
    )
}

/// And the bandwidth it can reach.
fn ebs_maximum(case: &str, body: &str) -> i64 {
    whole(
        case,
        body,
        &["ebsInfo", "ebsOptimizedInfo", "maximumBandwidthInMbps"],
    )
}

/// The core counts a size whose cores are enabled in GROUPS publishes: the multiples of one
/// group up to its own `cores`, from two groups up — written once here rather than spelled per
/// row, so a row carries the size and its group rather than a list.
fn core_counts_in_groups_of(cores: i64, group: i64) -> Vec<String> {
    (1..=cores)
        .filter(|count| count % group == 0 && *count >= group * 2)
        .map(|count| count.to_string())
        .collect()
}

/// The hardware figures AWS publishes for one size of a family offered a flexible share of its
/// host, beside the full-share sibling of the same size on the same hardware.
#[derive(Debug, Clone, Copy)]
struct FlexShare {
    /// `m7i-flex.4xlarge` and the like.
    instance_type: &'static str,
    /// The size's full-share sibling on the same host, which publishes the ceiling this size
    /// bursts to and twice the bandwidth it sustains from the `xlarge` up.
    sibling: &'static str,
    /// Its EBS-optimized performance as (the sustained Mbps the integer member reports, the
    /// sustained MB/s, the Mbps it reaches).
    ebs_bandwidth: (i64, f64, i64),
    /// (the IOPS it sustains, the IOPS it reaches).
    ebs_iops: (i64, i64),
    /// The EBS volumes it holds attached.
    ebs_attachments: i64,
    /// Its network performance, as the published table writes that column.
    network_performance: &'static str,
    /// Its network card's bandwidth in Gbps, as (the figure it sustains, the figure it reaches).
    network_bandwidth: (f64, f64),
    /// The ENA queues each of its interfaces is given by default.
    ena_queues: i64,
}

/// The whole published ladder of the general purpose `flex` family: every size AWS offers it at.
const FLEX_SHARES: [FlexShare; 7] = [
    FlexShare {
        instance_type: "m7i-flex.large",
        sibling: "m7i.large",
        ebs_bandwidth: (312, 39.0625, 10_000),
        ebs_iops: (2_500, 40_000),
        ebs_attachments: 32,
        network_performance: "Up to 12.5 Gigabit",
        network_bandwidth: (0.39, 12.5),
        ena_queues: 1,
    },
    FlexShare {
        instance_type: "m7i-flex.xlarge",
        sibling: "m7i.xlarge",
        ebs_bandwidth: (625, 78.125, 10_000),
        ebs_iops: (3_600, 40_000),
        ebs_attachments: 32,
        network_performance: "Up to 12.5 Gigabit",
        network_bandwidth: (0.781, 12.5),
        ena_queues: 2,
    },
    FlexShare {
        instance_type: "m7i-flex.2xlarge",
        sibling: "m7i.2xlarge",
        ebs_bandwidth: (1_250, 156.25, 10_000),
        ebs_iops: (6_000, 40_000),
        ebs_attachments: 32,
        network_performance: "Up to 12.5 Gigabit",
        network_bandwidth: (1.562, 12.5),
        ena_queues: 4,
    },
    FlexShare {
        instance_type: "m7i-flex.4xlarge",
        sibling: "m7i.4xlarge",
        ebs_bandwidth: (2_500, 312.5, 10_000),
        ebs_iops: (12_000, 40_000),
        ebs_attachments: 32,
        network_performance: "Up to 12.5 Gigabit",
        network_bandwidth: (3.125, 12.5),
        ena_queues: 4,
    },
    FlexShare {
        instance_type: "m7i-flex.8xlarge",
        sibling: "m7i.8xlarge",
        ebs_bandwidth: (5_000, 625.0, 10_000),
        ebs_iops: (20_000, 40_000),
        ebs_attachments: 32,
        network_performance: "Up to 12.5 Gigabit",
        network_bandwidth: (6.25, 12.5),
        ena_queues: 4,
    },
    FlexShare {
        instance_type: "m7i-flex.12xlarge",
        sibling: "m7i.12xlarge",
        ebs_bandwidth: (7_500, 937.5, 15_000),
        ebs_iops: (30_000, 60_000),
        ebs_attachments: 32,
        network_performance: "Up to 18.75 Gigabit",
        network_bandwidth: (9.375, 18.75),
        ena_queues: 4,
    },
    FlexShare {
        instance_type: "m7i-flex.16xlarge",
        sibling: "m7i.16xlarge",
        ebs_bandwidth: (10_000, 1_250.0, 20_000),
        ebs_iops: (40_000, 80_000),
        ebs_attachments: 48,
        network_performance: "Up to 25 Gigabit",
        network_bandwidth: (12.5, 25.0),
        ena_queues: 4,
    },
];

/// Rule: every published figure of a `flex` size is the one AWS publishes for THAT size.
#[tokio::test]
async fn a_flex_share_size_reports_its_own_published_figures() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in FLEX_SHARES {
        let case = row.instance_type;
        let body = described(case, &router, row.instance_type).await;

        let (baseline_mbps, baseline_mb_per_second, maximum_mbps) = row.ebs_bandwidth;
        let (baseline_iops, maximum_iops) = row.ebs_iops;
        for (member, expected) in [
            ("baselineBandwidthInMbps", baseline_mbps),
            ("baselineIops", baseline_iops),
            ("maximumBandwidthInMbps", maximum_mbps),
            ("maximumIops", maximum_iops),
        ] {
            let got = whole(case, &body, &["ebsInfo", "ebsOptimizedInfo", member]);
            assert_eq!(
                got, expected,
                "case {case:?}: expected {member} {expected}, got {got}"
            );
        }
        // The throughput members are the bandwidth ones in the other unit, which is how the
        // published table's Mbps and MB/s columns relate — and a size whose sustained figure is
        // not a whole number of Mbps carries the UNtruncated figure here.
        for (member, expected) in [
            ("baselineThroughputInMBps", baseline_mb_per_second),
            (
                "maximumThroughputInMBps",
                maximum_mbps as f64 / MEGABITS_PER_MEGABYTE,
            ),
        ] {
            let got = number(case, &body, &["ebsInfo", "ebsOptimizedInfo", member]);
            assert!(
                (got - expected).abs() < THROUGHPUT_TOLERANCE,
                "case {case:?}: expected {member} {expected}, got {got}"
            );
        }

        let got = whole(case, &body, &["ebsInfo", "maximumEbsAttachments"]);
        assert_eq!(
            got, row.ebs_attachments,
            "case {case:?}: expected maximumEbsAttachments {}, got {got}",
            row.ebs_attachments
        );
        let got = required_instance_type_member(case, &body, &["ebsInfo", "attachmentLimitType"]);
        assert_eq!(
            got, "dedicated",
            "case {case:?}: the volumes of this host are carried on EBS hardware of the type's \
             own, expected attachmentLimitType \"dedicated\", got {got:?}"
        );

        let got = required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            got, row.network_performance,
            "case {case:?}: expected networkPerformance {:?}, got {got:?}",
            row.network_performance
        );

        let (baseline_gbps, peak_gbps) = row.network_bandwidth;
        for (member, expected) in [
            ("baselineBandwidthInGbps", baseline_gbps),
            ("peakBandwidthInGbps", peak_gbps),
        ] {
            let got = number(
                case,
                &body,
                &["networkInfo", "networkCards", "item", member],
            );
            assert!(
                (got - expected).abs() < THROUGHPUT_TOLERANCE,
                "case {case:?}: expected networkCards.{member} {expected}, got {got}"
            );
        }
        let got = whole(
            case,
            &body,
            &[
                "networkInfo",
                "networkCards",
                "item",
                "defaultEnaQueueCountPerInterface",
            ],
        );
        assert_eq!(
            got, row.ena_queues,
            "case {case:?}: expected defaultEnaQueueCountPerInterface {}, got {got}",
            row.ena_queues
        );
    }
}

/// Rule: a `flex` size is GUARANTEED half of what its full-share sibling of the same size is,
/// and reaches the same ceiling — stated as the invariant rather than as the figures, over
/// every size whose sibling's published baseline is its ladder's own.
#[tokio::test]
async fn a_flex_share_sustains_half_its_siblings_bandwidth_and_reaches_its_ceiling() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in FLEX_SHARES {
        // The narrowest row of the ladder is the one irregular rung: its sibling publishes a
        // figure above the line's own rate, which the `flex` row halves the RATE of rather than
        // that figure, so the pair is held to the ceiling alone.
        let halves_its_sibling = row.instance_type != "m7i-flex.large";
        let case = format!("{} against {}", row.instance_type, row.sibling);
        let flex = described(&case, &router, row.instance_type).await;
        let full = described(&case, &router, row.sibling).await;

        if halves_its_sibling {
            let flex_baseline = ebs_baseline(&case, &flex);
            let full_baseline = ebs_baseline(&case, &full);
            assert_eq!(
                flex_baseline * 2,
                full_baseline,
                "case {case:?}: expected the flex size to sustain half its sibling's \
                 {full_baseline} Mbps, got {flex_baseline}"
            );
        }
        let flex_maximum = ebs_maximum(&case, &flex);
        let full_maximum = ebs_maximum(&case, &full);
        assert_eq!(
            flex_maximum, full_maximum,
            "case {case:?}: expected the flex size to reach its sibling's {full_maximum} Mbps, \
             got {flex_maximum}"
        );

        // One host, one published attachment limit and one kind of it.
        for member in ["maximumEbsAttachments", "attachmentLimitType"] {
            let flex_limit = required_instance_type_member(&case, &flex, &["ebsInfo", member]);
            let full_limit = required_instance_type_member(&case, &full, &["ebsInfo", member]);
            assert_eq!(
                flex_limit, full_limit,
                "case {case:?}: two sizes of one host publish one {member}, got {flex_limit:?} \
                 and {full_limit:?}"
            );
        }
    }
}

/// Rule: what a size whose share of its host is not a fixed allocation is OFFERED is published
/// per type — a flag whose answer is "no" is reported with that answer.
#[tokio::test]
async fn a_flex_share_size_reports_the_capabilities_it_is_offered() {
    let (router, _engine) = super::ec2_query::emulator();

    // One row per member, spread over the ladder so no size carries the whole claim: a flexible
    // share is offered neither a Dedicated Host nor a cluster placement group, none of the Nitro
    // features its generation otherwise carries, and On-Demand hibernation at every size of it —
    // which the memory of its widest sizes does not take away.
    let rows: [(&str, Vec<&str>, &str); 12] = [
        ("m7i-flex.large", vec!["dedicatedHostsSupported"], "false"),
        ("m7i-flex.16xlarge", vec!["dedicatedHostsSupported"], "false"),
        ("m7i-flex.xlarge", vec!["nitroEnclavesSupport"], "unsupported"),
        ("m7i-flex.12xlarge", vec!["hibernationSupported"], "true"),
        ("m7i-flex.16xlarge", vec!["hibernationSupported"], "true"),
        ("m7i-flex.large", vec!["hibernationSupported"], "true"),
        (
            "m7i-flex.2xlarge",
            vec!["networkInfo", "enaSrdSupported"],
            "false",
        ),
        (
            "m7i-flex.4xlarge",
            vec!["networkInfo", "flexibleEnaQueuesSupport"],
            "unsupported",
        ),
        (
            "m7i-flex.8xlarge",
            vec!["networkInfo", "secondaryNetworkSupported"],
            "false",
        ),
        (
            "m7i-flex.8xlarge",
            vec!["networkInfo", "ipv4AddressesPerSecondaryInterface"],
            "0",
        ),
        ("m7i-flex.16xlarge", vec!["nitroEnclavesSupport"], "unsupported"),
        (
            "m7i-flex.12xlarge",
            vec!["networkInfo", "enaSrdSupported"],
            "false",
        ),
    ];

    for (instance_type, path, expected) in rows {
        let case = format!("{instance_type} {}", path.join("/"));
        let body = described(&case, &router, instance_type).await;
        let got = required_instance_type_member(&case, &body, &path);
        assert_eq!(
            got, expected,
            "case {case:?}: expected {} {expected:?}, got {got:?}",
            path.join("/")
        );
    }
}

/// Rule: the LISTS a `flex` size publishes are its own.
#[tokio::test]
async fn a_flex_share_size_reports_its_own_published_lists() {
    let (router, _engine) = super::ec2_query::emulator();

    let rows: [(&str, Vec<&str>, Vec<&str>); 4] = [
        (
            "m7i-flex.2xlarge",
            vec!["placementGroupInfo", "supportedStrategies"],
            vec!["partition", "spread"],
        ),
        // The full-share sibling of the same host IS offered a cluster group, so the pair above
        // and below is the rule rather than one list.
        (
            "m7i.2xlarge",
            vec!["placementGroupInfo", "supportedStrategies"],
            vec!["cluster", "partition", "spread"],
        ),
        (
            "m7i-flex.16xlarge",
            vec!["processorInfo", "supportedFeatures"],
            vec!["nested-virtualization", "metal-compatibility"],
        ),
        (
            "m7i-flex.large",
            vec!["placementGroupInfo", "supportedStrategies"],
            vec!["partition", "spread"],
        ),
    ];

    for (instance_type, path, expected) in rows {
        let case = format!("{instance_type} {}", path.join("/"));
        let body = described(&case, &router, instance_type).await;
        let got = reported_instance_type_list(&case, &body, &path);
        assert_eq!(
            got,
            owned(&expected),
            "case {case:?}: expected {} {expected:?}, got {got:?}",
            path.join("/")
        );
    }
}

/// Rule: the core counts a type can be configured with are the type's own published list —
/// reported as a LIST whatever its length, and never every integer up to the type's cores.
#[tokio::test]
async fn published_core_counts_are_the_types_own_list() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows: the widest size of a Graviton family whose cores sit on both of its host's sockets
    // and the plain family carved out of the SAME host; three widths of an eighth generation
    // Intel family whose cores are enabled in groups that grow with the width, beside the
    // sibling of the same host at one of them; the FPGA accelerated size whose published column
    // is its own; and a narrow size whose published list is ONE pair, which is still a list.
    let rows: [(&str, Vec<String>); 10] = [
        ("c8gn.48xlarge", core_counts_in_groups_of(192, 2)),
        ("c8g.48xlarge", core_counts_in_groups_of(192, 2)),
        ("c8i.24xlarge", core_counts_in_groups_of(48, 2)),
        ("c8id.24xlarge", core_counts_in_groups_of(48, 2)),
        ("c8i.48xlarge", core_counts_in_groups_of(96, 3)),
        ("c8i.96xlarge", core_counts_in_groups_of(192, 6)),
        (
            "f2.48xlarge",
            paired_core_counts_in_domains_of(96, 12)
                .into_iter()
                .map(|count| count.to_string())
                .collect(),
        ),
        (
            "d3.xlarge",
            vec!["1".to_string(), "2".to_string()],
        ),
        // A previous generation family whose published column starts at ONE core per socket
        // rather than two, so the floor of such a list is a fact of the row as much as its step.
        (
            "r5.4xlarge",
            owned(&["2", "4", "6", "8"]),
        ),
        (
            "i3en.12xlarge",
            (1..=24_i64)
                .filter(|count| count % 2 == 0)
                .map(|count| count.to_string())
                .collect(),
        ),
    ];

    for (instance_type, expected) in rows {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        let got = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        assert_eq!(
            got, expected,
            "case {case:?}: expected vCpuInfo.validCores {expected:?}, got {got:?}"
        );
        assert!(
            !got.is_empty(),
            "case {case:?}: a type publishes the core counts it can be configured with as a \
             list, got {got:?}"
        );
        let bare = reported_instance_type_member(case, &body, &["vCpuInfo", "validCores"])
            .unwrap_or_default();
        assert!(
            bare.trim().is_empty(),
            "case {case:?}: validCores carries its counts as <item> entries rather than as a bare \
             value, got {bare:?}"
        );
    }
}

/// Rule, at the narrow end of a ladder: a type that is EBS-optimized reports its baseline
/// figures whatever how small they are — a published baseline under one Mbps of a megabyte is
/// still a published baseline, so the member carries it rather than being left out.
#[tokio::test]
async fn a_narrow_ebs_optimized_type_reports_its_published_baseline() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows: the narrowest size of a network optimized Graviton family, whose baseline is one
    // vCPU's worth of its host's rate, and the narrowest `flex` size of each of the two
    // seventh generation Intel families, whose baseline is half a vCPU's worth and so carries a
    // fraction the integer member cannot hold.
    let rows: [(&str, i64, f64, i64, i64, i64); 3] = [
        ("c8gn.medium", 625, 78.125, 2_500, 10_000, 40_000),
        ("m7i-flex.large", 312, 39.0625, 2_500, 10_000, 40_000),
        ("c7i-flex.large", 312, 39.0625, 2_500, 10_000, 40_000),
    ];

    for (instance_type, baseline_mbps, baseline_mb_per_second, baseline_iops, maximum_mbps, maximum_iops) in
        rows
    {
        let case = instance_type;
        let body = described(case, &router, instance_type).await;
        for (member, expected) in [
            ("baselineBandwidthInMbps", baseline_mbps),
            ("baselineIops", baseline_iops),
            ("maximumBandwidthInMbps", maximum_mbps),
            ("maximumIops", maximum_iops),
        ] {
            let got = whole(case, &body, &["ebsInfo", "ebsOptimizedInfo", member]);
            assert_eq!(
                got, expected,
                "case {case:?}: expected {member} {expected}, got {got}"
            );
        }
        let got = number(
            case,
            &body,
            &["ebsInfo", "ebsOptimizedInfo", "baselineThroughputInMBps"],
        );
        assert!(
            (got - baseline_mb_per_second).abs() < THROUGHPUT_TOLERANCE,
            "case {case:?}: expected baselineThroughputInMBps {baseline_mb_per_second}, got {got}"
        );
    }
}

/// Rule, the other half: two types built on ONE host publish one set of that host's figures, and
/// a size's dedicated EBS row is its share of the host's own.
#[tokio::test]
async fn families_on_one_host_publish_one_set_of_its_figures() {
    let (router, _engine) = super::ec2_query::emulator();

    // The eighth generation Intel compute optimized family and the one carved out of the same
    // hardware with local NVMe devices: same width, same host, so the interface count, the core
    // counts and the EBS row are the host's rather than each family's.
    let case = "c8i.24xlarge against c8id.24xlarge";
    let plain = described(case, &router, "c8i.24xlarge").await;
    let storage = described(case, &router, "c8id.24xlarge").await;
    let member = "maximumNetworkInterfaces";
    let left = whole(case, &plain, &["networkInfo", member]);
    let right = whole(case, &storage, &["networkInfo", member]);
    assert_eq!(
        left, right,
        "case {case:?}: two families of one host publish one {member}, got {left} and {right}"
    );
    let left = reported_instance_type_list(case, &plain, &["vCpuInfo", "validCores"]);
    let right = reported_instance_type_list(case, &storage, &["vCpuInfo", "validCores"]);
    assert_eq!(
        left, right,
        "case {case:?}: one host enables its cores one way, got {left:?} and {right:?}"
    );
    assert_eq!(
        ebs_baseline(case, &plain),
        ebs_baseline(case, &storage),
        "case {case:?}: one host publishes one EBS row for this width of it"
    );

    // The dense NVMe storage family: every size from the first whose share passes the ceiling
    // its narrower rows burst to sustains THAT share of the host's own figures, dedicated.
    let case = "the dense NVMe storage ladder";
    let host = described(case, &router, "i3en.metal").await;
    let host_baseline = ebs_baseline(case, &host);
    for (instance_type, sizes_per_host) in [("i3en.6xlarge", 4), ("i3en.12xlarge", 2)] {
        let body = described(instance_type, &router, instance_type).await;
        let baseline = ebs_baseline(instance_type, &body);
        assert_eq!(
            baseline * sizes_per_host,
            host_baseline,
            "case {instance_type:?}: expected a {sizes_per_host}th of the host's \
             {host_baseline} Mbps, got {baseline}"
        );
        let maximum = ebs_maximum(instance_type, &body);
        assert_eq!(
            maximum, baseline,
            "case {instance_type:?}: a dedicated share is the figure the size reaches as well \
             as the one it sustains, got {maximum} against {baseline}"
        );
    }

    // And the bare metal size of that host draws its volumes from the host's own pool, where the
    // virtualized size of the same width spends those slots on its devices and interfaces.
    let case = "i3en.metal against i3en.24xlarge";
    let virtualized = described(case, &router, "i3en.24xlarge").await;
    let metal_attachments = whole(case, &host, &["ebsInfo", "maximumEbsAttachments"]);
    let shared_attachments = whole(case, &virtualized, &["ebsInfo", "maximumEbsAttachments"]);
    assert_eq!(
        metal_attachments, 31,
        "case {case:?}: expected the whole host's published pool of 31 volumes, got \
         {metal_attachments}"
    );
    assert!(
        metal_attachments > shared_attachments,
        "case {case:?}: expected the bare metal size to hold more volumes than the virtualized \
         size of the same width, got {metal_attachments} against {shared_attachments}"
    );
}
