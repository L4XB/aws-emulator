// SPDX-License-Identifier: CC0-1.0

//! The per-type hardware facts `DescribeInstanceTypes` serves for the families this change
//! records, driven over the wire the service speaks through the shared `super::ec2_query`
//! harness.
//!
//! The rule under test: A TYPE'S HARDWARE FACTS ARE THE PUBLISHED ROW OF THAT TYPE, AND TWO
//! FAMILIES CARVED OUT OF ONE HOST PUBLISH ONE ROW AT A GIVEN WIDTH — the memory per vCPU is what
//! the family letter changes, while the EBS-optimized figures, the volume attachment limit and its
//! kind, the network column of the instance and of each of its cards, the ENA queue counts, the
//! core counts the type can be configured with and the capability flags are the HOST's published
//! figures. So none of them is a smooth function of the size multiplier in the name, a modelled
//! member AWS populates is never absent, and a capability flag is the type's own answer rather
//! than its generation's.
//!
//! Each table spans what the rule generalises over — the family, the place of a size on its
//! ladder, the number of network cards, the bare metal size against the virtualized one that holds
//! the same host — so no row is the specification.

use super::ec2_query::{
    self, assert_published_ebs, described_instance_type, instance_type_member_number,
    reported_instance_type_list, reported_instance_type_member, required_instance_type_member,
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

/// Rule: the four EBS-optimized figures of a type are its published row — the share of its host's
/// allocation its width holds, as a baseline it bursts above up to the family's ceiling until that
/// share IS the ceiling — so they are not its neighbour's scaled by the ratio of their vCPUs.
///
/// The rows differ along the family (the eighth generation Graviton general purpose one, the block
/// storage optimized share of that generation's `b` host, the eighth generation Intel network
/// optimized general purpose one and the third generation AMD EPYC memory optimized one), along
/// the place of the size on its ladder (a size that bursts above what it sustains, the first size
/// whose share is dedicated, a wider dedicated one and the size that holds a whole host) and along
/// the bare metal size against the virtualized sizes of its host.
#[tokio::test]
async fn ebs_figures_are_the_published_row_of_the_type() {
    /// One row: the case, its instance type and the four figures AWS publishes for it
    /// (sustained Mbps, sustained IOPS, the Mbps it reaches, the IOPS it reaches).
    struct EbsRow {
        case: &'static str,
        instance_type: &'static str,
        ebs: (f64, f64, f64, f64),
    }

    let (router, _engine) = ec2_query::emulator();
    let rows: [EbsRow; 10] = [
        EbsRow {
            case: "the narrowest Graviton4 general purpose size, which bursts above its share",
            instance_type: "m8g.medium",
            ebs: (315.0, 2_500.0, 10_000.0, 40_000.0),
        },
        EbsRow {
            case: "the size of that family whose share reaches the ceiling it bursts to",
            instance_type: "m8g.8xlarge",
            ebs: (10_000.0, 40_000.0, 10_000.0, 40_000.0),
        },
        EbsRow {
            case: "a wider dedicated size of it",
            instance_type: "m8g.16xlarge",
            ebs: (20_000.0, 80_000.0, 20_000.0, 80_000.0),
        },
        EbsRow {
            case: "the bare metal size that holds its whole host",
            instance_type: "m8g.metal-48xl",
            ebs: (40_000.0, 240_000.0, 40_000.0, 240_000.0),
        },
        EbsRow {
            case: "a block storage optimized Graviton4 size below its host's dedicated share",
            instance_type: "m8gb.large",
            ebs: (3_125.0, 15_000.0, 25_000.0, 120_000.0),
        },
        EbsRow {
            case: "the first size of that family whose share is dedicated",
            instance_type: "m8gb.4xlarge",
            ebs: (25_000.0, 120_000.0, 25_000.0, 120_000.0),
        },
        EbsRow {
            case: "the size of that family that holds the whole host",
            instance_type: "m8gb.48xlarge",
            ebs: (300_000.0, 1_440_000.0, 300_000.0, 1_440_000.0),
        },
        EbsRow {
            case: "an eighth generation Intel network optimized general purpose size",
            instance_type: "m8ine.2xlarge",
            ebs: (2_500.0, 12_000.0, 10_000.0, 40_000.0),
        },
        EbsRow {
            case: "an AMD EPYC Milan memory optimized size that bursts above its share",
            instance_type: "r6a.4xlarge",
            ebs: (5_000.0, 20_000.0, 10_000.0, 40_000.0),
        },
        EbsRow {
            case: "the size of that family whose IOPS still grow where its bandwidth stops",
            instance_type: "r6a.32xlarge",
            ebs: (40_000.0, 160_000.0, 40_000.0, 160_000.0),
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        assert_published_ebs(case, &body, row.ebs);
    }
}

/// Rule: how many EBS volumes a type holds attached, and whether that limit is the volumes' own or
/// one shared with its interfaces and devices, are published per type — so the limit grows with the
/// share of its host a size holds rather than being one figure per hypervisor, and a bare metal
/// size reports what its host's own pool leaves.
#[tokio::test]
async fn volume_attachment_limits_are_the_types_own() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, &str, &str); 9] = [
        (
            "a Graviton4 general purpose size whose volumes are on hardware of its own",
            "m8g.12xlarge",
            "dedicated",
            "32",
        ),
        (
            "the next width of that family, whose limit grows with it",
            "m8g.16xlarge",
            "dedicated",
            "48",
        ),
        (
            "a wider one still",
            "m8g.24xlarge",
            "dedicated",
            "64",
        ),
        (
            "the size that holds the whole host",
            "m8g.48xlarge",
            "dedicated",
            "128",
        ),
        (
            "the bare metal size of half that host, which shares its host's one pool",
            "m8g.metal-24xl",
            "dedicated",
            "39",
        ),
        (
            "a block storage optimized size of the same generation",
            "m8gb.4xlarge",
            "dedicated",
            "32",
        ),
        (
            "the width of that family where its limit grows",
            "m8gb.16xlarge",
            "dedicated",
            "48",
        ),
        (
            "an eighth generation Intel network optimized general purpose size",
            "m8ine.large",
            "dedicated",
            "32",
        ),
        // The AMD EPYC Milan host attaches its volumes out of the pool shared with the
        // interfaces, so its limit is the `shared` kind at every size and the bare metal size
        // reports the volumes a bare metal instance is published with.
        (
            "the bare metal size of the AMD EPYC Milan memory optimized family",
            "r6a.metal",
            "shared",
            "31",
        ),
    ];

    for (case, instance_type, limit_type, attachments) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (member, expected) in [
            ("attachmentLimitType", limit_type),
            ("maximumEbsAttachments", attachments),
        ] {
            let got = required_instance_type_member(case, &body, &["ebsInfo", member]);
            assert_eq!(
                got, expected,
                "case {case:?}: expected {instance_type} to report {member} {expected:?}, got \
                 {got:?}"
            );
        }
    }
}

/// What one network card of a type carries, as its row publishes it.
struct CardNetwork {
    case: &'static str,
    instance_type: &'static str,
    /// `NetworkInfo$NetworkPerformance` — the whole instance's column.
    instance_performance: &'static str,
    /// `NetworkCardInfo$NetworkPerformance` — the column of ONE of its cards.
    card_performance: &'static str,
    baseline_gbps: f64,
    peak_gbps: f64,
}

/// Rule: the network figure of a type is the published share of its host that its width holds, and
/// the column a card publishes is the column of what IT carries — the whole instance's where one
/// card carries the instance's network, and the card's own share where that network is spread over
/// more than one card.
///
/// The rows differ along the number of cards (one, and the two a whole host's bandwidth is carried
/// on), along the place of the size on its ladder (a size that bursts above what it sustains, one
/// whose share is dedicated, the whole host) and along the family, including the two whose
/// published share is a fraction of a Gigabit written to a different precision on the instance and
/// on its card.
#[tokio::test]
async fn a_card_publishes_the_published_share_of_its_host() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [CardNetwork; 7] = [
        CardNetwork {
            case: "the narrowest Graviton4 general purpose size, which bursts to its ceiling",
            instance_type: "m8g.medium",
            instance_performance: "Up to 12.5 Gigabit",
            card_performance: "Up to 12.5 Gigabit",
            baseline_gbps: 0.52,
            peak_gbps: 12.5,
        },
        CardNetwork {
            case: "a dedicated share of that same host",
            instance_type: "m8g.16xlarge",
            instance_performance: "30 Gigabit",
            card_performance: "30 Gigabit",
            baseline_gbps: 30.0,
            peak_gbps: 30.0,
        },
        CardNetwork {
            case: "the narrowest block storage optimized size, whose card rounds differently",
            instance_type: "m8gb.medium",
            instance_performance: "Up to 16.66 Gigabit",
            card_performance: "Up to 16.67 Gigabit",
            baseline_gbps: 2.083,
            peak_gbps: 16.666,
        },
        CardNetwork {
            case: "the size of that family that holds a whole host on two cards",
            instance_type: "m8gb.48xlarge",
            instance_performance: "400 Gigabit",
            card_performance: "200 Gigabit",
            baseline_gbps: 200.0,
            peak_gbps: 200.0,
        },
        CardNetwork {
            case: "the narrowest Intel network optimized size, whose share is a fraction",
            instance_type: "m8ine.large",
            instance_performance: "3.125 Gigabit",
            card_performance: "3.12 Gigabit",
            baseline_gbps: 3.125,
            peak_gbps: 3.125,
        },
        CardNetwork {
            case: "the size of that family that holds its whole host",
            instance_type: "m8ine.12xlarge",
            instance_performance: "75 Gigabit",
            card_performance: "75 Gigabit",
            baseline_gbps: 75.0,
            peak_gbps: 75.0,
        },
        CardNetwork {
            case: "an AMD EPYC Milan memory optimized size below its host's dedicated share",
            instance_type: "r6a.4xlarge",
            instance_performance: "Up to 12.5 Gigabit",
            card_performance: "Up to 12.5 Gigabit",
            baseline_gbps: 6.25,
            peak_gbps: 12.5,
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let instance =
            required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            instance, row.instance_performance,
            "case {case:?}: expected {} to publish networkPerformance {:?}, got {instance:?}",
            row.instance_type, row.instance_performance
        );
        let path = card("networkPerformance");
        let reported = required_instance_type_member(case, &body, &path_of(&path));
        assert_eq!(
            reported, row.card_performance,
            "case {case:?}: expected the card of {} to publish networkPerformance {:?}, got \
             {reported:?}",
            row.instance_type, row.card_performance
        );
        for (member, expected) in [
            ("baselineBandwidthInGbps", row.baseline_gbps),
            ("peakBandwidthInGbps", row.peak_gbps),
        ] {
            let path = card(member);
            let actual = instance_type_member_number(case, &body, &path_of(&path));
            assert!(
                (actual - expected).abs() < 0.0005,
                "case {case:?}: expected the card of {} to report {member} {expected}, got \
                 {actual}",
                row.instance_type
            );
        }
    }
}

/// Rule: a capability flag, a connection-tracking default and an adapter figure are the type's own
/// published answers, so two sizes of one family disagree where AWS publishes them differently and
/// the bare metal size of a host does not answer as the virtualized sizes of that same host.
#[tokio::test]
async fn capability_and_adapter_answers_are_the_types_own() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, Vec<&str>, &str); 18] = [
        // The Graviton4 general purpose host: its adapter takes a fixed number of ENA queues, no
        // session's packets are copied under its guest and it takes no interface attachment from a
        // secondary network, so no private address at all is available on one.
        (
            "m8g.16xlarge",
            vec!["networkInfo", "flexibleEnaQueuesSupport"],
            "unsupported",
        ),
        (
            "m8g.16xlarge",
            vec!["networkInfo", "ipv4AddressesPerSecondaryInterface"],
            "0",
        ),
        (
            "m8g.16xlarge",
            vec!["networkInfo", "secondaryNetworkSupported"],
            "false",
        ),
        (
            "m8g.16xlarge",
            vec!["networkInfo", "trafficMirroringSupport"],
            "unsupported",
        ),
        // Its narrowest size takes two interfaces of four private addresses, which is not the
        // count its step of the size ladder publishes.
        (
            "m8g.medium",
            vec!["networkInfo", "maximumNetworkInterfaces"],
            "2",
        ),
        (
            "m8g.medium",
            vec!["networkInfo", "ipv4AddressesPerInterface"],
            "4",
        ),
        // An enclave is offered from two vCPUs up on this architecture rather than from the four
        // an x86 type needs.
        ("m8g.large", vec!["nitroEnclavesSupport"], "supported"),
        // The bare metal sizes of that host: with no local data to carry over they are offered
        // CloudWatch action based recovery, reboot migration, the PTP hardware clock of the
        // generation, the Elastic Fabric Adapter and ENA Express.
        ("m8g.metal-24xl", vec!["autoRecoverySupported"], "true"),
        ("m8g.metal-24xl", vec!["rebootMigrationSupport"], "supported"),
        ("m8g.metal-24xl", vec!["phcSupport"], "supported"),
        (
            "m8g.metal-24xl",
            vec!["networkInfo", "efaInfo", "maximumEfaInterfaces"],
            "1",
        ),
        (
            "m8g.metal-24xl",
            vec!["networkInfo", "enaSrdSupported"],
            "true",
        ),
        // The block storage optimized host carries no local PTP hardware clock, holds an
        // established TCP connection for the shorter idle timeout of the newest hardware, and
        // takes no interface beyond the ones a size publishes once its queues are configured.
        ("m8gb.2xlarge", vec!["phcSupport"], "unsupported"),
        (
            "m8gb.2xlarge",
            vec![
                "networkInfo",
                "connectionTrackingConfiguration",
                "defaultTcpEstablishedTimeout",
            ],
            "350",
        ),
        // The Intel network optimized host is offered neither on a Dedicated Host nor with
        // hibernation, and ENA Express is offered at no size of its general purpose family.
        ("m8ine.2xlarge", vec!["dedicatedHostsSupported"], "false"),
        ("m8ine.2xlarge", vec!["hibernationSupported"], "false"),
        (
            "m8ine.2xlarge",
            vec!["networkInfo", "enaSrdSupported"],
            "false",
        ),
        // ENA Express on the AMD EPYC Milan host: not at the narrow widths, which carry less
        // dedicated bandwidth than its transport needs, and on the bare metal size.
        (
            "r6a.2xlarge",
            vec!["networkInfo", "enaSrdSupported"],
            "false",
        ),
    ];

    for (instance_type, path, expected) in rows {
        let case = format!("{instance_type} {}", path.join("/"));
        let body = described_instance_type(&case, &router, REGION, instance_type).await;
        let members: Vec<&str> = path.clone();
        let got = required_instance_type_member(&case, &body, &members);
        assert_eq!(
            got,
            expected,
            "case {case:?}: expected {} {expected:?}, got {got:?}",
            path.join("/")
        );
    }
}

/// Rule: a modelled member AWS populates for a type is never absent — a list the type publishes is
/// served whole, in the order AWS writes it.
///
/// The rows differ along the member (the bandwidth weightings a launch may ask for, the boot modes
/// a bare metal size is offered) and along the family.
#[tokio::test]
async fn published_lists_are_served_whole() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, Vec<&str>, Vec<&str>); 4] = [
        (
            "a Graviton4 general purpose size, whose bandwidth can be weighted either way",
            "m8g.16xlarge",
            vec!["networkInfo", "bandwidthWeightings"],
            vec!["default", "ebs-1", "vpc-1"],
        ),
        (
            "the narrowest size of that family, which publishes the same three",
            "m8g.medium",
            vec!["networkInfo", "bandwidthWeightings"],
            vec!["default", "ebs-1", "vpc-1"],
        ),
        (
            "its bare metal size, whose boot modes are the hypervisor-less ones",
            "r6a.metal",
            vec!["supportedBootModes"],
            vec!["legacy-bios"],
        ),
        (
            "the card of a size offered the Elastic Fabric Adapter",
            "m8g.24xlarge",
            vec!["networkInfo", "networkCards", "item", "interfaceTypeSet"],
            vec!["interface", "efa", "efa-only"],
        ),
    ];

    for (case, instance_type, path, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let members: Vec<&str> = path.clone();
        let got = reported_instance_type_list(case, &body, &members);
        let expected: Vec<String> = expected.iter().map(|value| value.to_string()).collect();
        assert_eq!(
            got,
            expected,
            "case {case:?}: expected {instance_type} to publish {} {expected:?}, got {got:?}",
            path.join("/")
        );
    }
}

/// Rule: the core counts a type can be configured with (`VCpuInfo$ValidCores`) are the ones
/// published for it — the counts its hardware enables, in the step they are taken in, ending at the
/// type's own cores — not every count from one up to them.
#[tokio::test]
async fn valid_cores_are_the_counts_published_for_the_type() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, Vec<&str>); 4] = [
        (
            "an AMD EPYC Milan 24-core size, whose list jumps past one compute complex",
            "r6a.12xlarge",
            vec!["1", "2", "3", "4", "5", "6", "7", "8", "16", "24"],
            ),
        (
            "the 32-core size of that family, whose list is pairs and then every core",
            "r6a.16xlarge",
            vec!["4", "6", "8", "10", "12", "14", "16", "32"],
        ),
        (
            "the size of it that holds every core of both processors",
            "r6a.48xlarge",
            vec!["8", "12", "16", "20", "24", "28", "32", "64", "96"],
        ),
        (
            "the 48-core size, which takes a core on each of its two processors at a time",
            "r6a.24xlarge",
            vec!["4", "6", "8", "10", "12", "14", "16", "32", "48"],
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

/// Rule: a size whose cores sit on BOTH of its host's processor sockets takes them one per socket,
/// so its published counts are the even ones from two cores on each socket up to its own — whatever
/// the cores that size holds.
///
/// The rows are the whole-host size of two families on two different Graviton4 hosts, read against
/// the cores each of them reports rather than against a count written here, so the claim is the
/// STEP and the floor the rule names.
#[tokio::test]
async fn a_two_socket_size_publishes_the_even_counts_of_its_sockets() {
    let (router, _engine) = ec2_query::emulator();
    for (case, instance_type) in [
        ("the whole-host Graviton4 general purpose size", "m8g.48xlarge"),
        (
            "the whole-host size of the block storage optimized family on that generation",
            "m8gb.48xlarge",
        ),
    ] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let cores = instance_type_member_number(case, &body, &["vCpuInfo", "defaultCores"]) as i64;
        let expected: Vec<String> = (2..=cores / 2).map(|pair| (pair * 2).to_string()).collect();
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish the even counts up to its {cores} \
             cores, got {reported:?}"
        );
    }
}

/// Rule: two families carved out of ONE host publish one row at a given width — the memory per vCPU
/// is what the family letter changes — so their EBS figures, attachment limit and network column
/// agree size for size while their memory does not.
///
/// The pairs differ along the host (the Graviton4 general purpose one, its block storage optimized
/// sibling, the eighth generation Intel network optimized one and the third generation AMD EPYC
/// one) and along the width at which the pair is read.
#[tokio::test]
async fn families_on_one_host_publish_one_row_and_differ_only_in_memory() {
    let (router, _engine) = ec2_query::emulator();
    let pairs: [(&str, &str, &str); 4] = [
        (
            "the Graviton4 general purpose host, read at a dedicated width",
            "m8g.16xlarge",
            "c8g.16xlarge",
        ),
        (
            "its block storage optimized sibling, at the first dedicated width",
            "m8gb.4xlarge",
            "c8gb.4xlarge",
        ),
        (
            "the eighth generation Intel network optimized host",
            "m8ine.2xlarge",
            "c8ine.2xlarge",
        ),
        (
            "the third generation AMD EPYC host, read at a bursting width",
            "r6a.4xlarge",
            "m6a.4xlarge",
        ),
    ];

    for (case, one, other) in pairs {
        let first = described_instance_type(case, &router, REGION, one).await;
        let second = described_instance_type(case, &router, REGION, other).await;
        let shared: [Vec<&str>; 7] = [
            vec!["ebsInfo", "attachmentLimitType"],
            vec!["ebsInfo", "maximumEbsAttachments"],
            vec!["ebsInfo", "ebsOptimizedInfo", "baselineBandwidthInMbps"],
            vec!["ebsInfo", "ebsOptimizedInfo", "baselineIops"],
            vec!["ebsInfo", "ebsOptimizedInfo", "maximumBandwidthInMbps"],
            vec!["ebsInfo", "ebsOptimizedInfo", "maximumIops"],
            vec!["networkInfo", "networkPerformance"],
        ];
        for path in shared {
            let members: Vec<&str> = path.clone();
            let mine = reported_instance_type_member(case, &first, &members);
            let theirs = reported_instance_type_member(case, &second, &members);
            assert_eq!(
                mine,
                theirs,
                "case {case:?}: expected {one} and {other} to publish one {}, got {mine:?} and \
                 {theirs:?}",
                path.join("/")
            );
        }
        for member in ["baselineBandwidthInGbps", "peakBandwidthInGbps"] {
            let path = card(member);
            let mine = instance_type_member_number(case, &first, &path_of(&path));
            let theirs = instance_type_member_number(case, &second, &path_of(&path));
            assert!(
                (mine - theirs).abs() < 0.0005,
                "case {case:?}: expected the cards of {one} and {other} to report one {member}, \
                 got {mine} and {theirs}"
            );
        }
        let mine = instance_type_member_number(case, &first, &["memoryInfo", "sizeInMiB"]);
        let theirs = instance_type_member_number(case, &second, &["memoryInfo", "sizeInMiB"]);
        assert!(
            mine > theirs,
            "case {case:?}: expected {one} to carry more memory than {other}, got {mine} and \
             {theirs} MiB"
        );
    }
}
