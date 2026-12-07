// SPDX-License-Identifier: CC0-1.0

//! The published rows of the pre-Nitro and early Nitro families beside an eighth generation
//! Intel one, driven over the wire this service speaks (`ec2Query`, an
//! `application/x-www-form-urlencoded` POST answered with XML; README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! The rule under test: every member `DescribeInstanceTypes` reports about an instance type's
//! NETWORK hardware, its CORE configuration and the host features around them is the figure
//! AWS publishes for that one type, taken from the type's own catalog row — the bandwidth one
//! of its network cards sustains and the one it can reach
//! (`NetworkCardInfo$BaselineBandwidthInGbps` / `$PeakBandwidthInGbps`), the ENA queues each
//! interface of that card is given (`$DefaultEnaQueueCountPerInterface`), the interfaces it
//! attaches and the addresses one of them takes (`NetworkInfo$MaximumNetworkInterfaces` /
//! `$Ipv4AddressesPerInterface` / `$Ipv6AddressesPerInterface`), the core counts it can be
//! configured with (`VCpuInfo$ValidCores`, a LIST), the EBS figures its optimized mode carries
//! and whether the packets of a session may be copied under its guest
//! (`$TrafficMirroringSupport`) — and no share of the host, size multiplier or hardware
//! generation stands in for any of them.
//!
//! The tables span what the rule generalises over rather than one report's rows: nine families
//! on eight different hosts — two pre-Nitro storage ones, a pre-Nitro general purpose one, a
//! pre-Nitro high-memory one, a Broadwell storage one, a Graviton2 storage one, an early Nitro
//! memory optimized pair (one of them network optimized) and an Intel Xeon 6 compute one — and,
//! within each, the narrowest size, the sizes that burst above their baseline, the sizes whose
//! figure is dedicated, the largest virtualized size and a bare metal size where the family has
//! one. The rows therefore differ in bandwidth, in burst ceiling, in queue count, in interface
//! and address limits, in the SHAPE of the published core list and in the host features, so no
//! single row can be read as the specification.
//!
//! The figures are the ones AWS states per type: each family's own instance-type specification
//! page (its network performance and the two Gbps figures behind that column, the ENA queue
//! counts of its adapter), the "Amazon EBS optimized instance types" table, the "IP addresses
//! per network interface per instance type" table (the interface and address limits) and the
//! "CPU cores and threads per CPU core per instance type" table (the core counts a size
//! publishes).

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    assert_published_ebs, described_instance_type, instance_type_member_number,
    reported_instance_type_list, reported_instance_type_member,
};

/// The Region every call here is signed for; the catalog is the same in each.
const REGION: &str = "us-east-1";

/// How close two bandwidth figures must be to count as the same published figure: these are
/// exact decimals, so this is slack for the text-to-float round trip rather than a tolerance on
/// the value itself.
const SAME_FIGURE: f64 = 0.001;

/// The body `DescribeInstanceTypes` answers for exactly one instance type.
async fn described(case: &str, router: &MultiServiceRouter, instance_type: &str) -> String {
    described_instance_type(case, router, REGION, instance_type).await
}

/// The published network card of one instance type.
#[derive(Debug, Clone, Copy)]
struct PublishedCard {
    /// `i3.8xlarge` and the like.
    instance_type: &'static str,
    /// The bandwidth one card sustains, in Gbps.
    baseline_gbps: f64,
    /// The bandwidth it can reach, in Gbps.
    peak_gbps: f64,
    /// The ENA queues each interface attached to that card is given by default.
    ena_queues: i64,
}

/// Every card row of the nine families, with the figures AWS publishes for each.
///
/// The ladders disagree in every direction the rule generalises over: a pre-Nitro size whose
/// published ceiling is its own (1.2 and 2.8 Gigabit) beside one that bursts to its host's whole
/// figure; a size that holds HALF its host and publishes a dedicated 12 Gigabit where the column
/// beside it writes a round 10; a Graviton2 storage ladder whose baselines are shares of a 50
/// Gigabit host under one 25 Gigabit ceiling and whose queue count DOUBLES with the size; an
/// early Nitro pair on one host where the network optimized variant's own adapter carries four
/// times the queues of the plain one from the `4xlarge` up; and an Intel Xeon 6 size whose
/// baseline is not a whole number of Gigabit at all.
const PUBLISHED_CARDS: [PublishedCard; 34] = [
    // The dense HDD storage family on the Xen hypervisor: its adapter gives every interface
    // eight queues, whatever the size.
    PublishedCard { instance_type: "h1.2xlarge", baseline_gbps: 2.5, peak_gbps: 10.0, ena_queues: 8 },
    PublishedCard { instance_type: "h1.4xlarge", baseline_gbps: 5.0, peak_gbps: 10.0, ena_queues: 8 },
    PublishedCard { instance_type: "h1.8xlarge", baseline_gbps: 12.0, peak_gbps: 12.0, ena_queues: 8 },
    PublishedCard { instance_type: "h1.16xlarge", baseline_gbps: 25.0, peak_gbps: 25.0, ena_queues: 8 },
    // The older SSD storage family, whose published column carries WORDS: the two figures
    // behind them are the family's own.
    PublishedCard { instance_type: "i2.xlarge", baseline_gbps: 0.7, peak_gbps: 2.8, ena_queues: 8 },
    PublishedCard { instance_type: "i2.4xlarge", baseline_gbps: 2.0, peak_gbps: 10.0, ena_queues: 8 },
    PublishedCard { instance_type: "i2.8xlarge", baseline_gbps: 10.0, peak_gbps: 10.0, ena_queues: 8 },
    // The Broadwell storage family: a baseline ladder of its own, a dedicated 12 Gigabit at the
    // size that holds half the host, and the host's 25 on the widest sizes.
    PublishedCard { instance_type: "i3.large", baseline_gbps: 0.75, peak_gbps: 10.0, ena_queues: 8 },
    PublishedCard { instance_type: "i3.2xlarge", baseline_gbps: 2.5, peak_gbps: 10.0, ena_queues: 8 },
    PublishedCard { instance_type: "i3.8xlarge", baseline_gbps: 12.0, peak_gbps: 12.0, ena_queues: 8 },
    PublishedCard { instance_type: "i3.16xlarge", baseline_gbps: 25.0, peak_gbps: 25.0, ena_queues: 8 },
    PublishedCard { instance_type: "i3.metal", baseline_gbps: 25.0, peak_gbps: 25.0, ena_queues: 8 },
    // The Graviton2 storage family: shares of a 50 Gigabit host under one 25 Gigabit ceiling,
    // and a queue count that doubles with the size up to the whole adapter's thirty-two.
    PublishedCard { instance_type: "is4gen.medium", baseline_gbps: 1.562, peak_gbps: 25.0, ena_queues: 1 },
    PublishedCard { instance_type: "is4gen.large", baseline_gbps: 3.125, peak_gbps: 25.0, ena_queues: 2 },
    PublishedCard { instance_type: "is4gen.xlarge", baseline_gbps: 6.25, peak_gbps: 25.0, ena_queues: 4 },
    PublishedCard { instance_type: "is4gen.2xlarge", baseline_gbps: 12.5, peak_gbps: 25.0, ena_queues: 8 },
    PublishedCard { instance_type: "is4gen.4xlarge", baseline_gbps: 25.0, peak_gbps: 25.0, ena_queues: 16 },
    PublishedCard { instance_type: "is4gen.8xlarge", baseline_gbps: 50.0, peak_gbps: 50.0, ena_queues: 32 },
    // The pre-Nitro general purpose family: two sizes whose published ceiling is their own, two
    // that burst to the host's whole figure, and two that hold a dedicated share of it.
    PublishedCard { instance_type: "m4.large", baseline_gbps: 0.45, peak_gbps: 1.2, ena_queues: 8 },
    PublishedCard { instance_type: "m4.xlarge", baseline_gbps: 0.75, peak_gbps: 2.8, ena_queues: 8 },
    PublishedCard { instance_type: "m4.2xlarge", baseline_gbps: 1.0, peak_gbps: 10.0, ena_queues: 8 },
    PublishedCard { instance_type: "m4.4xlarge", baseline_gbps: 2.0, peak_gbps: 10.0, ena_queues: 8 },
    PublishedCard { instance_type: "m4.10xlarge", baseline_gbps: 10.0, peak_gbps: 10.0, ena_queues: 8 },
    PublishedCard { instance_type: "m4.16xlarge", baseline_gbps: 25.0, peak_gbps: 25.0, ena_queues: 8 },
    // The early Nitro memory optimized family, and the network optimized variant of the same
    // host: one adapter gives eight queues at every size, the other thirty-two from the
    // `4xlarge` up.
    PublishedCard { instance_type: "r5d.large", baseline_gbps: 0.75, peak_gbps: 10.0, ena_queues: 8 },
    PublishedCard { instance_type: "r5d.24xlarge", baseline_gbps: 25.0, peak_gbps: 25.0, ena_queues: 8 },
    PublishedCard { instance_type: "r5dn.large", baseline_gbps: 2.1, peak_gbps: 25.0, ena_queues: 8 },
    PublishedCard { instance_type: "r5dn.4xlarge", baseline_gbps: 16.25, peak_gbps: 25.0, ena_queues: 32 },
    PublishedCard { instance_type: "r5dn.metal", baseline_gbps: 100.0, peak_gbps: 100.0, ena_queues: 32 },
    // The pre-Nitro high-memory family: a baseline ladder of its own under the host's 10
    // Gigabit ceiling, with the same eight queues per interface at every size.
    PublishedCard { instance_type: "x1e.xlarge", baseline_gbps: 0.625, peak_gbps: 10.0, ena_queues: 8 },
    PublishedCard { instance_type: "x1e.8xlarge", baseline_gbps: 5.0, peak_gbps: 10.0, ena_queues: 8 },
    PublishedCard { instance_type: "x1e.32xlarge", baseline_gbps: 25.0, peak_gbps: 25.0, ena_queues: 8 },
    // And the Intel Xeon 6 compute family with local devices, whose narrow size sustains a
    // fraction of a Gigabit and whose bare metal size drives the whole adapter.
    PublishedCard { instance_type: "c8id.large", baseline_gbps: 0.937, peak_gbps: 12.5, ena_queues: 2 },
    PublishedCard { instance_type: "c8id.metal-96xl", baseline_gbps: 100.0, peak_gbps: 100.0, ena_queues: 32 },
];

/// The card members `instance_type` reports, as (baseline Gbps, peak Gbps, ENA queues).
async fn reported_card(
    router: &MultiServiceRouter,
    instance_type: &str,
) -> (f64, f64, Option<String>) {
    let case = instance_type;
    let body = described(case, router, instance_type).await;
    let card = |member: &str| -> f64 {
        instance_type_member_number(
            case,
            &body,
            &["networkInfo", "networkCards", "item", member],
        )
    };
    let queues = reported_instance_type_member(
        case,
        &body,
        &[
            "networkInfo",
            "networkCards",
            "item",
            "defaultEnaQueueCountPerInterface",
        ],
    );
    (
        card("baselineBandwidthInGbps"),
        card("peakBandwidthInGbps"),
        queues,
    )
}

/// Rule: each of the three card members is the figure published for that instance type.
#[tokio::test]
async fn published_cards_carry_the_bandwidth_and_queues_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in PUBLISHED_CARDS {
        let case = row.instance_type;
        let (baseline, peak, queues) = reported_card(&router, case).await;
        assert!(
            (baseline - row.baseline_gbps).abs() < SAME_FIGURE,
            "case {case:?}: expected baselineBandwidthInGbps {}, got {baseline}",
            row.baseline_gbps
        );
        assert!(
            (peak - row.peak_gbps).abs() < SAME_FIGURE,
            "case {case:?}: expected peakBandwidthInGbps {}, got {peak}",
            row.peak_gbps
        );
        assert_eq!(
            queues.as_deref(),
            Some(row.ena_queues.to_string().as_str()),
            "case {case:?}: expected defaultEnaQueueCountPerInterface {}, got {queues:?}",
            row.ena_queues
        );
    }
}

/// Rule, as an invariant over the whole table: a card sustains no more than it can reach, and
/// the published figures do NOT follow the size multiplier — two families at ONE size disagree
/// about both the bandwidth and the queues, where the multiplier is equal.
#[tokio::test]
async fn published_cards_are_bounded_and_do_not_follow_the_size_multiplier() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in PUBLISHED_CARDS {
        let case = row.instance_type;
        let (baseline, peak, queues) = reported_card(&router, case).await;
        assert!(
            baseline > 0.0 && baseline <= peak + SAME_FIGURE,
            "case {case:?}: a card sustains at most what it reaches, got {baseline}/{peak}"
        );
        let queues: i64 = queues
            .unwrap_or_else(|| panic!("case {case:?}: the card reports its default queue count"))
            .parse()
            .unwrap_or_else(|_| panic!("case {case:?}: the queue count is a number"));
        assert!(
            queues > 0,
            "case {case:?}: an interface is given at least one queue, got {queues}"
        );
    }

    // 8 vCPUs each: a pre-Nitro general purpose size sustains 1.0 Gigabit where a Broadwell
    // storage one sustains 2.5, and a Graviton2 storage one of the same width sustains 12.5.
    for (left, right) in [
        ("m4.2xlarge", "i3.2xlarge"),
        ("i3.2xlarge", "is4gen.2xlarge"),
        // 16 vCPUs each: one interface is given eight queues on the Broadwell storage family
        // and sixteen on the Graviton2 one.
        ("i3.4xlarge", "is4gen.4xlarge"),
    ] {
        let case = format!("{left} beside {right}");
        let (left_baseline, _, left_queues) = reported_card(&router, left).await;
        let (right_baseline, _, right_queues) = reported_card(&router, right).await;
        assert_ne!(
            (format!("{left_baseline}"), left_queues.clone()),
            (format!("{right_baseline}"), right_queues.clone()),
            "case {case:?}: two families of one size publish different cards"
        );
    }
}

/// The published interface limits of one size of the Intel Xeon 6 compute family with local
/// devices: the interfaces it attaches and the addresses one of them takes.
#[derive(Debug, Clone, Copy)]
struct PublishedInterfaces {
    /// `c8id.16xlarge` and the like.
    instance_type: &'static str,
    /// The most network interfaces it can have attached.
    interfaces: f64,
    /// The private IPv4 addresses each of them takes, which is also how many IPv6 addresses it
    /// takes.
    addresses: f64,
}

/// The whole interface ladder of that family, from its narrowest size to both bare metal ones.
///
/// Neither column is a function of the size: the interfaces climb in steps of their own and stop
/// at the twenty-four of the whole host, while the addresses climb to sixty-four on the sizes
/// that hold half the host or more — figures the generic size ladder reads as three of ten at
/// the `large` step and fifteen of fifty at the widest.
const PUBLISHED_INTERFACES: [PublishedInterfaces; 13] = [
    PublishedInterfaces { instance_type: "c8id.large", interfaces: 3.0, addresses: 20.0 },
    PublishedInterfaces { instance_type: "c8id.xlarge", interfaces: 4.0, addresses: 30.0 },
    PublishedInterfaces { instance_type: "c8id.2xlarge", interfaces: 4.0, addresses: 30.0 },
    PublishedInterfaces { instance_type: "c8id.4xlarge", interfaces: 8.0, addresses: 50.0 },
    PublishedInterfaces { instance_type: "c8id.8xlarge", interfaces: 10.0, addresses: 50.0 },
    PublishedInterfaces { instance_type: "c8id.12xlarge", interfaces: 12.0, addresses: 50.0 },
    PublishedInterfaces { instance_type: "c8id.16xlarge", interfaces: 16.0, addresses: 64.0 },
    PublishedInterfaces { instance_type: "c8id.24xlarge", interfaces: 20.0, addresses: 64.0 },
    PublishedInterfaces { instance_type: "c8id.32xlarge", interfaces: 24.0, addresses: 64.0 },
    PublishedInterfaces { instance_type: "c8id.48xlarge", interfaces: 24.0, addresses: 64.0 },
    PublishedInterfaces { instance_type: "c8id.96xlarge", interfaces: 24.0, addresses: 64.0 },
    PublishedInterfaces { instance_type: "c8id.metal-48xl", interfaces: 24.0, addresses: 64.0 },
    PublishedInterfaces { instance_type: "c8id.metal-96xl", interfaces: 24.0, addresses: 64.0 },
];

/// Rule: the interfaces a type attaches and the addresses one of them takes are the published
/// figures of that type, and an interface takes as many IPv6 addresses as private IPv4 ones.
#[tokio::test]
async fn published_rows_carry_the_interface_limits_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in PUBLISHED_INTERFACES {
        let case = row.instance_type;
        let body = described(case, &router, case).await;
        for (member, expected) in [
            ("maximumNetworkInterfaces", row.interfaces),
            ("ipv4AddressesPerInterface", row.addresses),
            ("ipv6AddressesPerInterface", row.addresses),
        ] {
            let actual = instance_type_member_number(case, &body, &["networkInfo", member]);
            assert!(
                (actual - expected).abs() < SAME_FIGURE,
                "case {case:?}: expected {member} {expected}, got {actual}"
            );
        }
    }
}

/// Rule, for the member whose published value is a LIST: the core counts a size can be
/// configured with (`VCpuInfo$ValidCores`) are the counts its own hardware is offered — never
/// one scalar standing in for the list.
#[tokio::test]
async fn published_rows_carry_the_core_counts_of_the_type_as_a_list() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows of four shapes: every second count from FOUR, every second count from two, every
    // second count up to half a host's cores, and every count at all — so no step, floor or
    // enumeration can be read off one row.
    let rows: [(&str, Vec<i32>); 6] = [
        ("r5d.24xlarge", (2..=24).map(|pair| pair * 2).collect()),
        ("r5dn.24xlarge", (1..=24).map(|pair| pair * 2).collect()),
        ("r5d.4xlarge", (1..=4).map(|pair| pair * 2).collect()),
        ("h1.16xlarge", (1..=16).map(|pair| pair * 2).collect()),
        ("c8id.24xlarge", (1..=48).collect()),
        ("c8id.96xlarge", (1..=192).collect()),
    ];

    for (instance_type, expected) in rows {
        let case = instance_type;
        let body = described(case, &router, case).await;
        let actual = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        let expected: Vec<String> = expected.iter().map(|cores| cores.to_string()).collect();
        assert_eq!(
            actual, expected,
            "case {case:?}: expected validCores {expected:?}, got {actual:?}"
        );
        // The invariant every row holds: the counts rise, and the widest of them is the cores
        // the type runs with.
        let counts: Vec<i64> = actual
            .iter()
            .map(|count| {
                count
                    .parse()
                    .unwrap_or_else(|_| panic!("case {case:?}: a core count, got {count:?}"))
            })
            .collect();
        assert!(
            counts.windows(2).all(|pair| pair[0] < pair[1]),
            "case {case:?}: the published counts rise, got {counts:?}"
        );
        let default_cores = instance_type_member_number(case, &body, &["vCpuInfo", "defaultCores"]);
        let widest = counts.last().copied().unwrap_or_default() as f64;
        assert!(
            (widest - default_cores).abs() < SAME_FIGURE,
            "case {case:?}: the widest published count is the type's {default_cores} cores, got \
             {widest}"
        );
    }
}

/// Rule, for the members around that hardware that AWS answers per type rather than per
/// hypervisor or per generation: the EBS figures of a pre-Nitro size's optimized mode, whether
/// the packets of a session may be copied under a guest, the processor features a virtualized
/// size publishes, and the boot modes and trusted platform module of a bare metal size.
#[tokio::test]
async fn published_rows_carry_the_host_features_around_that_hardware() {
    let (router, _engine) = super::ec2_query::emulator();

    // The pre-Nitro storage pair publishes ONE EBS figure per size rather than a baseline it
    // bursts above, and the narrowest size of the dense family publishes an IOPS figure of its
    // own rather than the ladder's multiple.
    for (instance_type, ebs) in [
        ("h1.2xlarge", (1_750.0, 12_000.0, 1_750.0, 12_000.0)),
        ("h1.4xlarge", (3_500.0, 20_000.0, 3_500.0, 20_000.0)),
        ("i2.xlarge", (500.0, 4_000.0, 500.0, 4_000.0)),
    ] {
        let case = instance_type;
        let body = described(case, &router, case).await;
        assert_published_ebs(case, &body, ebs);
    }

    // Two pre-Nitro storage families of the SAME era disagree about Traffic Mirroring, so the
    // member is the type's published answer and not its hypervisor's.
    for (instance_type, expected) in [
        ("h1.2xlarge", "supported"),
        ("h1.16xlarge", "supported"),
        ("i2.xlarge", "unsupported"),
        ("i2.8xlarge", "unsupported"),
    ] {
        let case = instance_type;
        let body = described(case, &router, case).await;
        let actual =
            reported_instance_type_member(case, &body, &["networkInfo", "trafficMirroringSupport"]);
        assert_eq!(
            actual.as_deref(),
            Some(expected),
            "case {case:?}: expected trafficMirroringSupport {expected:?}, got {actual:?}"
        );
    }

    // A virtualized size of the Xeon 6 compute family publishes its processor's hypervisor and
    // the compatibility of its guest with the family's bare metal hardware.
    for instance_type in ["c8id.large", "c8id.8xlarge", "c8id.48xlarge"] {
        let case = instance_type;
        let body = described(case, &router, case).await;
        let actual =
            reported_instance_type_list(case, &body, &["processorInfo", "supportedFeatures"]);
        let expected = ["nested-virtualization", "metal-compatibility"];
        assert_eq!(
            actual, expected,
            "case {case:?}: expected processorInfo.supportedFeatures {expected:?}, got {actual:?}"
        );
    }

    // A bare metal size of that family, with no hypervisor under it, publishes neither of them.
    for instance_type in ["c8id.metal-48xl", "c8id.metal-96xl"] {
        let case = instance_type;
        let body = described(case, &router, case).await;
        let processor = super::ec2_query::required(case, &body, "processorInfo");
        for feature in ["nested-virtualization", "metal-compatibility"] {
            assert!(
                !processor.contains(feature),
                "case {case:?}: a bare metal size publishes no {feature:?} processor feature, \
                 got {processor}"
            );
        }
    }

    // And a bare metal size of that family boots the host's own firmware — the legacy BIOS mode
    // alone — and publishes no trusted platform module, where a virtualized size of the same
    // family is offered both modes and the one its hypervisor presents.
    for (instance_type, modes, nitro_tpm) in [
        ("c8id.metal-48xl", vec!["legacy-bios"], "unsupported"),
        ("c8id.metal-96xl", vec!["legacy-bios"], "unsupported"),
        ("c8id.48xlarge", vec!["legacy-bios", "uefi"], "supported"),
    ] {
        let case = instance_type;
        let body = described(case, &router, case).await;
        let actual = reported_instance_type_list(case, &body, &["supportedBootModes"]);
        assert_eq!(
            actual, modes,
            "case {case:?}: expected supportedBootModes {modes:?}, got {actual:?}"
        );
        let actual = reported_instance_type_member(case, &body, &["nitroTpmSupport"]);
        assert_eq!(
            actual.as_deref(),
            Some(nitro_tpm),
            "case {case:?}: expected nitroTpmSupport {nitro_tpm:?}, got {actual:?}"
        );
    }

    // The interface types one card takes name both forms of the Elastic Fabric Adapter exactly
    // where the type is offered one, which the published list answers per type: the two widest
    // virtualized sizes of the Xeon 6 compute family and both bare metal ones are, and the
    // network optimized memory family's widest sizes are, where the size below them is not.
    for (instance_type, expected) in [
        (
            "c8id.48xlarge",
            vec!["interface", "efa", "efa-only"],
        ),
        (
            "c8id.metal-96xl",
            vec!["interface", "efa", "efa-only"],
        ),
        (
            "r5dn.24xlarge",
            vec!["interface", "efa", "efa-only"],
        ),
        ("r5dn.16xlarge", vec!["interface"]),
        ("c8id.24xlarge", vec!["interface"]),
    ] {
        let case = instance_type;
        let body = described(case, &router, case).await;
        let actual = reported_instance_type_list(
            case,
            &body,
            &["networkInfo", "networkCards", "item", "interfaceTypeSet"],
        );
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the card's interfaceTypeSet {expected:?}, got {actual:?}"
        );
    }
}
