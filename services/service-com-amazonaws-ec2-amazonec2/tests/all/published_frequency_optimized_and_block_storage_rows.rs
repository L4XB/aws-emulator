// SPDX-License-Identifier: CC0-1.0

//! The published rows of two families whose hardware no size multiplier yields, driven over the
//! wire this service speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST answered
//! with XML; README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: EVERY HARDWARE MEMBER `DescribeInstanceTypes` REPORTS IS THE FIGURE AWS
//! PUBLISHES FOR THAT ONE INSTANCE TYPE, served from the type's own stored row — the EBS
//! performance and attachment limit (`EbsInfo$EbsOptimizedInfo`, `$MaximumEbsAttachments`,
//! `$AttachmentLimitType`), the network card's two bandwidth figures and its queue counts
//! (`NetworkCardInfo$BaselineBandwidthInGbps`, `$PeakBandwidthInGbps`,
//! `$DefaultEnaQueueCountPerInterface`, `$MaximumEnaQueueCount`,
//! `$MaximumEnaQueueCountPerInterface`, `$AdditionalFlexibleNetworkInterfaces`), the interface
//! and address limits, the connection-tracking idle timeout, the processor's sustained
//! frequency, the core counts a caller may configure (`VCpuInfo$ValidCores`), the boot modes and
//! the feature flags (`$RebootMigrationSupport`, `$PhcSupport`, Traffic Mirroring). None of them
//! is a function of the family letter and the size token in the name.
//!
//! The tables span what the rule generalises over: two families on different hosts and
//! generations, and within each the narrowest size, the sizes that burst above their baseline,
//! the first size with a dedicated share, the widest virtualized size and the bare metal sizes —
//! so no one row reads as the specification. The closing test holds two families at ONE size
//! against each other, where every figure differs although the vCPUs do not.

use super::ec2_query::{
    assert_published_ebs, core_counts_in_domains_of, described_instance_type,
    instance_type_member_number, reported_instance_type_list, reported_instance_type_member,
    required_instance_type_member,
};

/// The Region every call here is signed for; the catalog is the same in each.
const REGION: &str = "us-east-1";

/// How close two bandwidth figures must be to count as the same published figure.
const BANDWIDTH_TOLERANCE: f64 = 0.001;

/// The published hardware of one instance type, as AWS's tables write it.
#[derive(Debug, Clone, Copy)]
struct PublishedRow {
    /// `m8azn.6xlarge` and the like.
    instance_type: &'static str,
    /// (sustained Mbps, sustained IOPS, Mbps it reaches, IOPS it reaches).
    ebs: (f64, f64, f64, f64),
    /// The EBS volumes it can hold attached, and whether that limit is the volumes' own.
    ebs_attachments: (f64, &'static str),
    /// Its network performance, as the published table writes that column.
    network_performance: &'static str,
    /// What one network card carries: (the Gbps it sustains, the Gbps it can reach).
    card_bandwidth: (f64, f64),
    /// The ENA queues each interface attached to that card is given by default.
    ena_queues: f64,
    /// (the interfaces it attaches, the private IPv4 addresses each of those takes).
    network_limits: (f64, f64),
    /// Its processor's sustained all-core frequency, in GHz.
    sustained_ghz: f64,
}

/// The rows of the eighth generation AMD family built for frequency and for the network: a
/// 96-vCPU host whose sustained EBS share is 625 Mbps and 2,500 IOPS per vCPU, whose network
/// column is its 200 Gigabit shared out over those vCPUs with a ceiling that climbs with the
/// share a burst size holds, and whose volumes are carried on EBS hardware of the type's own.
fn frequency_optimized_rows() -> Vec<PublishedRow> {
    vec![
        row(
            "m8azn.medium",
            (625.0, 2_500.0, 10_000.0, 40_000.0),
            (32.0, "dedicated"),
            "Up to 25 Gigabit",
            (2.5, 25.0, 1.0),
            (3.0, 4.0),
            5.0,
        ),
        row(
            "m8azn.large",
            (1_250.0, 5_000.0, 10_000.0, 40_000.0),
            (32.0, "dedicated"),
            "Up to 30 Gigabit",
            (5.0, 30.0, 2.0),
            (4.0, 20.0),
            5.0,
        ),
        row(
            "m8azn.xlarge",
            (2_500.0, 10_000.0, 10_000.0, 40_000.0),
            (32.0, "dedicated"),
            "Up to 40 Gigabit",
            (10.0, 40.0, 4.0),
            (4.0, 20.0),
            5.0,
        ),
        row(
            "m8azn.3xlarge",
            (7_500.0, 30_000.0, 10_000.0, 40_000.0),
            (32.0, "dedicated"),
            "Up to 50 Gigabit",
            (25.0, 50.0, 4.0),
            (8.0, 40.0),
            5.0,
        ),
        row(
            "m8azn.6xlarge",
            (15_000.0, 60_000.0, 15_000.0, 60_000.0),
            (32.0, "dedicated"),
            "50 Gigabit",
            (50.0, 50.0, 8.0),
            (8.0, 40.0),
            5.0,
        ),
        row(
            "m8azn.12xlarge",
            (30_000.0, 120_000.0, 30_000.0, 120_000.0),
            (64.0, "dedicated"),
            "100 Gigabit",
            (100.0, 100.0, 8.0),
            (16.0, 64.0),
            5.0,
        ),
        row(
            "m8azn.24xlarge",
            (60_000.0, 240_000.0, 60_000.0, 240_000.0),
            (128.0, "dedicated"),
            "200 Gigabit",
            (200.0, 200.0, 16.0),
            (16.0, 64.0),
            5.0,
        ),
        row(
            "m8azn.metal-12xl",
            (30_000.0, 120_000.0, 30_000.0, 120_000.0),
            (39.0, "dedicated"),
            "100 Gigabit",
            (100.0, 100.0, 8.0),
            (16.0, 64.0),
            5.0,
        ),
        row(
            "m8azn.metal-24xl",
            (60_000.0, 240_000.0, 60_000.0, 240_000.0),
            (79.0, "dedicated"),
            "200 Gigabit",
            (200.0, 200.0, 16.0),
            (16.0, 64.0),
            5.0,
        ),
    ]
}

/// And the rows of the fifth generation Intel memory optimized family whose volumes are carried
/// on EBS hardware of its own: EBS figures that reach 60,000 Mbps and 260,000 IOPS where the
/// plain family of the same host stops at 19,000 and 80,000, on that host's own network column
/// and with one queue count at every size of the ladder.
fn block_storage_rows() -> Vec<PublishedRow> {
    vec![
        row(
            "r5b.large",
            (1_250.0, 5_417.0, 10_000.0, 43_333.0),
            (27.0, "shared"),
            "Up to 10 Gigabit",
            (0.75, 10.0, 8.0),
            (3.0, 10.0),
            3.1,
        ),
        row(
            "r5b.xlarge",
            (2_500.0, 10_833.0, 10_000.0, 43_333.0),
            (27.0, "shared"),
            "Up to 10 Gigabit",
            (1.25, 10.0, 8.0),
            (4.0, 15.0),
            3.1,
        ),
        row(
            "r5b.2xlarge",
            (5_000.0, 21_667.0, 10_000.0, 43_333.0),
            (27.0, "shared"),
            "Up to 10 Gigabit",
            (2.5, 10.0, 8.0),
            (4.0, 15.0),
            3.1,
        ),
        row(
            "r5b.4xlarge",
            (10_000.0, 43_333.0, 10_000.0, 43_333.0),
            (27.0, "shared"),
            "Up to 10 Gigabit",
            (5.0, 10.0, 8.0),
            (8.0, 30.0),
            3.1,
        ),
        row(
            "r5b.8xlarge",
            (20_000.0, 86_667.0, 20_000.0, 86_667.0),
            (27.0, "shared"),
            "10 Gigabit",
            (10.0, 10.0, 8.0),
            (8.0, 30.0),
            3.1,
        ),
        row(
            "r5b.12xlarge",
            (30_000.0, 130_000.0, 30_000.0, 130_000.0),
            (27.0, "shared"),
            "12 Gigabit",
            (12.0, 12.0, 8.0),
            (8.0, 30.0),
            3.1,
        ),
        row(
            "r5b.16xlarge",
            (40_000.0, 173_333.0, 40_000.0, 173_333.0),
            (27.0, "shared"),
            "20 Gigabit",
            (20.0, 20.0, 8.0),
            (15.0, 50.0),
            3.1,
        ),
        row(
            "r5b.24xlarge",
            (60_000.0, 260_000.0, 60_000.0, 260_000.0),
            (27.0, "shared"),
            "25 Gigabit",
            (25.0, 25.0, 8.0),
            (15.0, 50.0),
            3.1,
        ),
        row(
            "r5b.metal",
            (60_000.0, 260_000.0, 60_000.0, 260_000.0),
            (31.0, "shared"),
            "25 Gigabit",
            (25.0, 25.0, 8.0),
            (15.0, 50.0),
            3.1,
        ),
    ]
}

/// One row of either table: the card's two bandwidth figures and its default queue count travel
/// together, those three being the one published fact of the type's adapter read three ways.
fn row(
    instance_type: &'static str,
    ebs: (f64, f64, f64, f64),
    ebs_attachments: (f64, &'static str),
    network_performance: &'static str,
    card: (f64, f64, f64),
    network_limits: (f64, f64),
    sustained_ghz: f64,
) -> PublishedRow {
    let (baseline_gbps, peak_gbps, ena_queues) = card;
    PublishedRow {
        instance_type,
        ebs,
        ebs_attachments,
        network_performance,
        card_bandwidth: (baseline_gbps, peak_gbps),
        ena_queues,
        network_limits,
        sustained_ghz,
    }
}

/// Rule: each member of a row is the figure published for that one type.
#[tokio::test]
async fn published_rows_serve_each_types_own_hardware_figures() {
    let (router, _engine) = super::ec2_query::emulator();

    let rows: Vec<PublishedRow> = frequency_optimized_rows()
        .into_iter()
        .chain(block_storage_rows())
        .collect();
    for row in rows {
        let case = row.instance_type;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        assert_published_ebs(case, &body, row.ebs);

        let (attachments, limit_type) = row.ebs_attachments;
        let reported =
            instance_type_member_number(case, &body, &["ebsInfo", "maximumEbsAttachments"]);
        assert!(
            (reported - attachments).abs() < BANDWIDTH_TOLERANCE,
            "case {case:?}: expected maximumEbsAttachments {attachments}, got {reported}"
        );
        let reported =
            required_instance_type_member(case, &body, &["ebsInfo", "attachmentLimitType"]);
        assert_eq!(
            reported, limit_type,
            "case {case:?}: expected attachmentLimitType {limit_type:?}, got {reported:?}"
        );

        let card = |member: &str| -> f64 {
            instance_type_member_number(
                case,
                &body,
                &["networkInfo", "networkCards", "item", member],
            )
        };
        let (baseline, peak) = row.card_bandwidth;
        for (member, expected) in [
            ("baselineBandwidthInGbps", baseline),
            ("peakBandwidthInGbps", peak),
            ("defaultEnaQueueCountPerInterface", row.ena_queues),
        ] {
            let reported = card(member);
            assert!(
                (reported - expected).abs() < BANDWIDTH_TOLERANCE,
                "case {case:?}: expected the card's {member} {expected}, got {reported}"
            );
        }
        let reported = required_instance_type_member(
            case,
            &body,
            &["networkInfo", "networkCards", "item", "networkPerformance"],
        );
        assert_eq!(
            reported, row.network_performance,
            "case {case:?}: expected the card's networkPerformance {:?}, got {reported:?}",
            row.network_performance
        );
        let reported = required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            reported, row.network_performance,
            "case {case:?}: the type and its one card report one networkPerformance, got \
             {reported:?}"
        );

        let (interfaces, addresses) = row.network_limits;
        for (member, expected) in [
            ("maximumNetworkInterfaces", interfaces),
            ("ipv4AddressesPerInterface", addresses),
        ] {
            let reported = instance_type_member_number(case, &body, &["networkInfo", member]);
            assert!(
                (reported - expected).abs() < BANDWIDTH_TOLERANCE,
                "case {case:?}: expected {member} {expected}, got {reported}"
            );
        }

        let reported = instance_type_member_number(
            case,
            &body,
            &["processorInfo", "sustainedClockSpeedInGhz"],
        );
        assert!(
            (reported - row.sustained_ghz).abs() < BANDWIDTH_TOLERANCE,
            "case {case:?}: expected sustainedClockSpeedInGhz {}, got {reported}",
            row.sustained_ghz
        );
    }
}

/// The queue ceilings, the flexible interfaces and the secondary-network answers one family
/// publishes and the other does not: a member a row publishes is reported, and a member no row
/// publishes stays absent rather than being invented.
#[tokio::test]
async fn published_queue_ceilings_and_secondary_network_answers_are_per_type() {
    let (router, _engine) = super::ec2_query::emulator();

    // (type, the queues one card holds, the most one interface may be given) — the published
    // counts of this adapter at each width, which no vCPU count yields.
    let ceilings = [
        ("m8azn.medium", 3.0, 1.0),
        ("m8azn.large", 8.0, 2.0),
        ("m8azn.xlarge", 16.0, 4.0),
        ("m8azn.3xlarge", 48.0, 16.0),
        ("m8azn.6xlarge", 96.0, 32.0),
        ("m8azn.12xlarge", 192.0, 64.0),
        ("m8azn.24xlarge", 384.0, 128.0),
        ("m8azn.metal-12xl", 192.0, 64.0),
        ("m8azn.metal-24xl", 384.0, 128.0),
    ];
    for (instance_type, per_card, per_interface) in ceilings {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (member, expected) in [
            ("maximumEnaQueueCount", per_card),
            ("maximumEnaQueueCountPerInterface", per_interface),
            // The card takes no interface beyond the ones the type publishes, which is a
            // published zero rather than an absent member.
            ("additionalFlexibleNetworkInterfaces", 0.0),
        ] {
            let reported = instance_type_member_number(
                case,
                &body,
                &["networkInfo", "networkCards", "item", member],
            );
            assert!(
                (reported - expected).abs() < BANDWIDTH_TOLERANCE,
                "case {case:?}: expected the card's {member} {expected}, got {reported}"
            );
        }
        // This family takes no interface attachment from a secondary network, so no private
        // address at all is available on one, and its connection tracking holds an established
        // TCP connection for the shorter idle timeout its hardware publishes.
        for (path, expected) in [
            (vec!["networkInfo", "secondaryNetworkSupported"], "false"),
            (vec!["networkInfo", "ipv4AddressesPerSecondaryInterface"], "0"),
            (
                vec![
                    "networkInfo",
                    "connectionTrackingConfiguration",
                    "defaultTcpEstablishedTimeout",
                ],
                "350",
            ),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {path:?} {expected:?}, got {reported:?}"
            );
        }
    }

    // The other family's rows publish no queue ceiling at all, so those members stay absent —
    // which is what AWS reports for a card whose queues cannot be redistributed.
    for instance_type in ["r5b.large", "r5b.8xlarge", "r5b.metal"] {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for member in [
            "maximumEnaQueueCount",
            "maximumEnaQueueCountPerInterface",
            "additionalFlexibleNetworkInterfaces",
        ] {
            let reported = reported_instance_type_member(
                case,
                &body,
                &["networkInfo", "networkCards", "item", member],
            );
            assert!(
                reported.is_none(),
                "case {case:?}: a card with no published {member} reports none, got {reported:?}"
            );
        }
    }
}

/// Rule: the core counts a caller may configure, the boot modes and the host-feature flags are
/// each the published answer for the one type — not the family's, and not the hypervisor's.
#[tokio::test]
async fn published_core_counts_boot_modes_and_feature_flags_are_per_type() {
    let (router, _engine) = super::ec2_query::emulator();

    // (type, the core counts it publishes, the threads each core runs) — a ladder that starts at
    // every count, goes up in twos on the sizes whose cores are taken a pair at a time, reaches
    // every count on the half-host size of one family, and is grouped into memory domains on the
    // widest of the other.
    let core_rows: Vec<(&str, Vec<i64>, i64)> = vec![
        ("r5b.large", vec![1], 2),
        ("r5b.xlarge", vec![1, 2], 2),
        ("r5b.2xlarge", vec![2, 4], 2),
        ("r5b.4xlarge", vec![2, 4, 6, 8], 2),
        ("r5b.8xlarge", (1..=16).filter(|c| c % 2 == 0).collect(), 2),
        (
            "r5b.24xlarge",
            (2..=48).filter(|c| c % 2 == 0).collect(),
            2,
        ),
        ("r5b.metal", (1..=48).collect(), 2),
        ("m8azn.medium", vec![1], 1),
        ("m8azn.xlarge", (1..=4).collect(), 1),
        ("m8azn.6xlarge", (1..=24).collect(), 1),
        ("m8azn.12xlarge", (1..=48).collect(), 1),
        ("m8azn.24xlarge", core_counts_in_domains_of(96, 12), 1),
        ("m8azn.metal-24xl", (1..=96).collect(), 1),
    ];
    for (instance_type, cores, threads) in core_rows {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        let expected: Vec<String> = cores.iter().map(i64::to_string).collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected validCores {expected:?}, got {reported:?}"
        );
        let reported =
            required_instance_type_member(case, &body, &["vCpuInfo", "defaultThreadsPerCore"]);
        assert_eq!(
            reported,
            threads.to_string(),
            "case {case:?}: expected defaultThreadsPerCore {threads}, got {reported:?}"
        );
    }

    // (type, member, the published answer) — reboot migration offered on a whole host that IS
    // migrated and refused where the hypervisor doing it is absent, a PTP clock carried by one
    // hardware generation's bare metal sizes alone, and Traffic Mirroring copied by the host's
    // own card on one family and by nothing on the other.
    let feature_rows = [
        ("r5b.large", "rebootMigrationSupport", "supported"),
        ("r5b.4xlarge", "rebootMigrationSupport", "supported"),
        ("r5b.metal", "rebootMigrationSupport", "supported"),
        ("m8azn.6xlarge", "rebootMigrationSupport", "supported"),
        ("m8azn.metal-24xl", "rebootMigrationSupport", "unsupported"),
        ("r5b.metal", "phcSupport", "unsupported"),
        ("m8azn.24xlarge", "phcSupport", "unsupported"),
        ("m8azn.metal-12xl", "phcSupport", "supported"),
    ];
    for (instance_type, member, expected) in feature_rows {
        let case = format!("{instance_type} {member}");
        let body = described_instance_type(&case, &router, REGION, instance_type).await;
        let reported = required_instance_type_member(&case, &body, &[member]);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {member} {expected:?}, got {reported:?}"
        );
    }

    // Whether the packets of a session can be copied under the guest is published per type too,
    // and a bare metal size — which reports no hypervisor at all — is where the two families
    // answer differently.
    let mirroring_rows = [
        ("r5b.large", "supported"),
        ("r5b.metal", "supported"),
        ("m8azn.12xlarge", "unsupported"),
        ("m8azn.metal-24xl", "unsupported"),
    ];
    for (instance_type, expected) in mirroring_rows {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported =
            required_instance_type_member(case, &body, &["networkInfo", "trafficMirroringSupport"]);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected trafficMirroringSupport {expected:?}, got {reported:?}"
        );
    }

    // The boot modes an x86 bare metal size of these generations is offered: the legacy BIOS one
    // ALONE, which is a one-entry list rather than the pair its architecture would give.
    for instance_type in ["r5b.metal", "m8azn.metal-12xl", "m8azn.metal-24xl"] {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["supportedBootModes"]);
        assert_eq!(
            reported,
            vec!["legacy-bios".to_string()],
            "case {case:?}: expected the legacy BIOS boot mode alone, got {reported:?}"
        );
    }
}

/// Rule, the sharp edge: a published row is NOT the size token's doing. Two families meet at one
/// size and their hardware figures disagree, whether or not they share the host rule behind one
/// of those figures.
#[tokio::test]
async fn two_families_at_one_size_publish_different_rows() {
    let (router, _engine) = super::ec2_query::emulator();

    // (the pair, whether its attachment limit agrees, whether its network column agrees): the
    // EBS performance of the two differs in every pair, while the other two members agree exactly
    // where the two families share the hardware behind them — a limit left by ONE host's shared
    // pool, and ONE host's published network column — which is the half of the rule a per-type row
    // must not break either.
    for (left, right, attachments_agree, network_agrees) in [
        // 96 vCPUs each, on two widths of one processor generation: the frequency- and
        // network-optimized host's whole width beside half of the plain family's.
        ("m8azn.24xlarge", "m8a.24xlarge", false, false),
        // 16 vCPUs each on ONE host: the same ladder step and the same network share, with and
        // without the family's own EBS hardware behind it.
        ("r5b.4xlarge", "r5.4xlarge", true, true),
    ] {
        let case = format!("{left} beside {right}");
        let left_body = described_instance_type(&case, &router, REGION, left).await;
        let right_body = described_instance_type(&case, &router, REGION, right).await;
        let vcpus = |body: &str| {
            instance_type_member_number(&case, body, &["vCpuInfo", "defaultVCpus"])
        };
        assert!(
            (vcpus(&left_body) - vcpus(&right_body)).abs() < BANDWIDTH_TOLERANCE,
            "case {case:?}: both rows must be the same size, got {} and {} vCPUs",
            vcpus(&left_body),
            vcpus(&right_body)
        );
        let figures = |body: &str| {
            (
                instance_type_member_number(
                    &case,
                    body,
                    &["ebsInfo", "ebsOptimizedInfo", "baselineIops"],
                ),
                instance_type_member_number(&case, body, &["ebsInfo", "maximumEbsAttachments"]),
                required_instance_type_member(&case, body, &["networkInfo", "networkPerformance"]),
            )
        };
        let (left_iops, left_attachments, left_network) = figures(&left_body);
        let (right_iops, right_attachments, right_network) = figures(&right_body);
        assert!(
            (left_iops - right_iops).abs() > BANDWIDTH_TOLERANCE,
            "case {case:?}: two families of one size publish different EBS IOPS, got \
             {left_iops} twice"
        );
        assert_eq!(
            (left_attachments - right_attachments).abs() < BANDWIDTH_TOLERANCE,
            attachments_agree,
            "case {case:?}: expected the attachment limits to agree: {attachments_agree}, got \
             {left_attachments} beside {right_attachments}"
        );
        assert_eq!(
            left_network == right_network,
            network_agrees,
            "case {case:?}: expected the network performance to agree: {network_agrees}, got \
             {left_network:?} beside {right_network:?}"
        );
    }
}
