// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the per-type facts of a family whose published
//! "Network performance" column is WORDS rather than a figure in Gigabit, and for the core
//! counts of a size whose cores sit on many processor sockets.
//!
//! The rules under test:
//!
//! 1. The two Gigabit figures of a network card (`NetworkCardInfo$BaselineBandwidthInGbps` and
//!    `$PeakBandwidthInGbps`) and the ENA queues one interface is given by default
//!    (`$DefaultEnaQueueCountPerInterface`) are facts AWS publishes for THAT instance type: a
//!    size's figures are read off its own catalog row rather than computed from the size
//!    multiplier in its name or from the words of its column. Two sizes one step apart on one of
//!    these ladders do not stand in the ratio of their sizes, two sizes of DIFFERENT families
//!    whose column carries the same words report different figures, and the ceiling a size
//!    reaches is its own row's rather than one its family shares.
//! 2. Whether a type supports Traffic Mirroring (`networkInfo.trafficMirroringSupport`) and
//!    reboot migration (`InstanceTypeInfo$RebootMigrationSupport`) is published per type too:
//!    copying the packets of a session and moving a running instance to another host are done by
//!    hardware a type either has or does not, so a family that has neither reports both
//!    `unsupported` at every size while a family that has both reports them `supported`.
//! 3. `VCpuInfo$ValidCores` carries the core counts AWS publishes for the type, as a LIST: a
//!    size that takes its cores one per processor SOCKET publishes the multiples of its sockets
//!    from its published floor up, rather than the single count of its default.
//!
//! Every call goes over the wire the service speaks, through the shared `super::ec2_query`
//! harness, and the rows of each table differ along what its rule generalises over: the family
//! and its hardware (the first and second generation Xen general purpose and memory optimized
//! families, the previous generation Xen ones, a Graviton2 storage optimized ladder), the place
//! of a size on its ladder (the narrowest size, a step whose figures do not double, the size
//! that holds its host), the published ceiling the size is held to, and how many sockets a
//! size's cores sit on. Each table carries a type the issue behind this suite did not name
//! (`m2.2xlarge`, `i4g.8xlarge`, `c3.large`) beside the ones it did.

use super::ec2_query::{
    self, described_instance_type, instance_type_member_number, reported_instance_type_list,
    required_instance_type_member,
};

/// The Region every call here is signed for. The published hardware of an instance type is the
/// same in every Region, so one Region covers the rules.
const REGION: &str = "us-west-2";

/// How close two published figures in Gbps have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.0001;

/// The member path of one figure of the first (and, for every type here, only) network card.
fn card(member: &str) -> [&str; 4] {
    ["networkInfo", "networkCards", "item", member]
}

/// One row of the first table: what one instance type's own published row serves for its card.
struct CardRow {
    /// The case the row stands for, named in every assertion it fails.
    case: &'static str,
    instance_type: &'static str,
    /// `NetworkCardInfo$BaselineBandwidthInGbps` and `$PeakBandwidthInGbps`.
    baseline_gbps: f64,
    peak_gbps: f64,
    /// `NetworkCardInfo$DefaultEnaQueueCountPerInterface`.
    queues: &'static str,
}

/// Rule 1: each row's type serves the bandwidth pair and the queue count published for that
/// type, whatever the words of its "Network performance" column and whatever its size.
///
/// The figures are each family's own published pair behind those words and the queue count of
/// its network device — read here through the catalog `crate::state::instance_type_info`
/// projects, which is the one site of these facts.
#[tokio::test]
async fn a_published_row_serves_the_network_figures_of_its_own_type() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [CardRow; 17] = [
        CardRow {
            case: "the smallest size of the first generation general purpose family",
            instance_type: "m1.small",
            baseline_gbps: 0.3,
            peak_gbps: 1.2,
            queues: "1",
        },
        CardRow {
            case: "the step above it, which sustains and reaches the same figures",
            instance_type: "m1.medium",
            baseline_gbps: 0.3,
            peak_gbps: 1.2,
            queues: "1",
        },
        CardRow {
            case: "a size of that ladder whose pair is its own rather than twice the step below",
            instance_type: "m1.large",
            baseline_gbps: 0.7,
            peak_gbps: 2.8,
            queues: "2",
        },
        CardRow {
            case: "the size of that ladder that holds its host and reaches the adapter",
            instance_type: "m1.xlarge",
            baseline_gbps: 1.0,
            peak_gbps: 10.0,
            queues: "4",
        },
        CardRow {
            case: "the narrowest size of the second generation memory optimized family",
            instance_type: "m2.xlarge",
            baseline_gbps: 0.3,
            peak_gbps: 1.2,
            queues: "1",
        },
        CardRow {
            case: "a middle size of that family, given one queue whatever its vCPUs",
            instance_type: "m2.2xlarge",
            baseline_gbps: 0.7,
            peak_gbps: 2.8,
            queues: "1",
        },
        CardRow {
            case: "the widest size of that family, which still publishes one queue",
            instance_type: "m2.4xlarge",
            baseline_gbps: 1.0,
            peak_gbps: 10.0,
            queues: "1",
        },
        CardRow {
            case: "the smallest size of the previous generation general purpose family",
            instance_type: "m3.medium",
            baseline_gbps: 0.3,
            peak_gbps: 1.2,
            queues: "1",
        },
        CardRow {
            case: "the step above it, whose ceiling is its own row's",
            instance_type: "m3.large",
            baseline_gbps: 0.7,
            peak_gbps: 2.8,
            queues: "2",
        },
        CardRow {
            case: "a size of that ladder that reaches the adapter's own figure",
            instance_type: "m3.xlarge",
            baseline_gbps: 1.0,
            peak_gbps: 10.0,
            queues: "4",
        },
        CardRow {
            case: "the widest size of that ladder, which sustains what the step below does",
            instance_type: "m3.2xlarge",
            baseline_gbps: 1.0,
            peak_gbps: 10.0,
            queues: "8",
        },
        CardRow {
            case: "the narrowest size of the previous generation memory optimized family",
            instance_type: "r3.large",
            baseline_gbps: 0.5,
            peak_gbps: 1.2,
            queues: "8",
        },
        CardRow {
            case: "a size of that family whose words match a narrower size's",
            instance_type: "r3.xlarge",
            baseline_gbps: 0.7,
            peak_gbps: 2.8,
            queues: "8",
        },
        CardRow {
            case: "the size of that family that holds the whole host",
            instance_type: "r3.8xlarge",
            baseline_gbps: 5.0,
            peak_gbps: 10.0,
            queues: "8",
        },
        CardRow {
            case: "a compute optimized size of the same Xen generation, whose pair differs",
            instance_type: "c3.large",
            baseline_gbps: 0.5,
            peak_gbps: 1.2,
            queues: "8",
        },
        CardRow {
            case: "the narrowest size of a Graviton2 storage ladder, held to a 10 Gigabit ceiling",
            instance_type: "i4g.large",
            baseline_gbps: 0.781,
            peak_gbps: 10.0,
            queues: "2",
        },
        CardRow {
            case: "a size of that ladder whose sustained share is dedicated",
            instance_type: "i4g.8xlarge",
            baseline_gbps: 18.75,
            peak_gbps: 18.75,
            queues: "8",
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        for (member, expected) in [
            ("baselineBandwidthInGbps", row.baseline_gbps),
            ("peakBandwidthInGbps", row.peak_gbps),
        ] {
            let actual = instance_type_member_number(case, &body, &card(member));
            assert!(
                (actual - expected).abs() < FIGURE_TOLERANCE,
                "case {case:?}: expected the card of {} to report {member} {expected}, got \
                 {actual}",
                row.instance_type
            );
        }
        let queues =
            required_instance_type_member(case, &body, &card("defaultEnaQueueCountPerInterface"));
        assert_eq!(
            queues, row.queues,
            "case {case:?}: expected the card of {} to report \
             defaultEnaQueueCountPerInterface {:?}, got {queues:?}",
            row.instance_type, row.queues
        );
        // The figure a card sustains is never above the one it reaches: one published pair.
        let baseline = instance_type_member_number(case, &body, &card("baselineBandwidthInGbps"));
        let peak = instance_type_member_number(case, &body, &card("peakBandwidthInGbps"));
        assert!(
            baseline <= peak + FIGURE_TOLERANCE,
            "case {case:?}: expected the sustained figure of {} to stay at or under the {peak} \
             it reaches, got {baseline}",
            row.instance_type
        );
    }
}

/// Rule 2: Traffic Mirroring and reboot migration are published per type, so a family whose
/// hardware does neither reports both `unsupported` at every size.
#[tokio::test]
async fn published_support_flags_follow_the_type_s_own_hardware() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, &str, &str); 7] = [
        (
            "the smallest previous generation general purpose size",
            "m3.medium",
            "unsupported",
            "unsupported",
        ),
        (
            "a middle size of that ladder",
            "m3.large",
            "unsupported",
            "unsupported",
        ),
        (
            "a wider size of that ladder",
            "m3.xlarge",
            "unsupported",
            "unsupported",
        ),
        (
            "the widest size of that ladder",
            "m3.2xlarge",
            "unsupported",
            "unsupported",
        ),
        (
            "a first generation size of the same era",
            "m1.large",
            "unsupported",
            "unsupported",
        ),
        (
            "a previous generation memory optimized size",
            "r3.2xlarge",
            "unsupported",
            "unsupported",
        ),
        (
            "a current generation size, whose hardware does both",
            "m6i.large",
            "supported",
            "supported",
        ),
    ];

    for (case, instance_type, mirroring, migration) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (path, expected) in [
            (
                vec!["networkInfo", "trafficMirroringSupport"],
                mirroring,
            ),
            (vec!["rebootMigrationSupport"], migration),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {instance_type} to report {path:?} {expected:?}, got \
                 {reported:?}"
            );
        }
    }
}

/// Rule 3: the core counts a size whose cores sit on many sockets publishes are the multiples
/// of those sockets from its published floor up, reported as the LIST the member is.
#[tokio::test]
async fn a_many_socket_size_publishes_its_core_counts_as_a_list() {
    let (router, _engine) = ec2_query::emulator();
    /// The counts an eight-socket High Memory server publishes: the multiples of its eight
    /// sockets from two cores per socket up to its 224.
    const EIGHT_SOCKET_COUNTS: [&str; 27] = [
        "16", "24", "32", "40", "48", "56", "64", "72", "80", "88", "96", "104", "112", "120",
        "128", "136", "144", "152", "160", "168", "176", "184", "192", "200", "208", "216", "224",
    ];
    let rows: [(&str, &str, &[&str]); 3] = [
        (
            "a High Memory server with its second thread per core shipped off",
            "u-6tb1.56xlarge",
            &EIGHT_SOCKET_COUNTS,
        ),
        (
            "the same server with that thread shipped on",
            "u-6tb1.112xlarge",
            &EIGHT_SOCKET_COUNTS,
        ),
        (
            "a two-socket size of the same era, whose counts go up in twos",
            "r3.8xlarge",
            &["2", "4", "6", "8", "10", "12", "14", "16"],
        ),
    ];

    for (case, instance_type, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish validCores {expected:?}, got \
             {reported:?}"
        );
        // The published default is one of the counts the type can be configured with.
        let default = required_instance_type_member(case, &body, &["vCpuInfo", "defaultCores"]);
        assert!(
            reported.contains(&default),
            "case {case:?}: expected the published counts {reported:?} of {instance_type} to \
             carry its default {default:?}"
        );
    }
}
