// SPDX-License-Identifier: CC0-1.0

//! The published core-count lists, ENA queue figures and Elastic Fabric Adapter interface types
//! of the instance-type catalog, driven over the wire this service speaks (`ec2Query`, an
//! `application/x-www-form-urlencoded` POST answered with XML; README.md / OPERATIONS.md "Wire
//! protocol").
//!
//! The rule under test: EVERY per-type figure `DescribeInstanceTypes` reports is a published fact
//! of that type, read off the catalog's row for it — the core counts a caller may configure
//! (`VCpuInfo$ValidCores`, a LIST of them), the queues an interface is given by default and the
//! queue ceilings of one network card (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`,
//! `$MaximumEnaQueueCount`, `$MaximumEnaQueueCountPerInterface`,
//! `$AdditionalFlexibleNetworkInterfaces`), the interface types a card takes
//! (`$InterfaceTypes`, which names BOTH forms of the adapter on a type offered one) and the
//! bandwidth, interface and address figures of the size — never a function of the size
//! multiplier in the name.
//!
//! Each table below spans what the rule generalises over: several families on different hosts,
//! the narrowest through the whole-host size of one ladder, a size whose share of its host is a
//! ceiling beside one whose share is dedicated, a size offered an adapter beside one that is
//! not, and a core-count list with a step, one with a floor, one that enumerates counts no step
//! describes and one that is a single count. The sizes the trace that filed this happened to
//! name are rows among many.

use super::ec2_query::{
    described_instance_type, instance_type_member_number, reported_instance_type_list,
    reported_instance_type_member, required, required_instance_type_member,
};

/// The Region every call here is signed for; the catalog is the same in each.
const REGION: &str = "us-east-1";

/// The published network row of one instance type: what the instance reports, and what the one
/// card it reports carries.
#[derive(Debug, Clone, Copy)]
struct Network {
    /// `c8ib.12xlarge` and the like.
    instance_type: &'static str,
    /// Its "Network performance" column, as the published table writes it.
    performance: &'static str,
    /// And the column ONE of its network cards publishes, which names what that card's hardware
    /// reaches to the hundredth of a Gigabit rather than restating the instance's column.
    card_performance: &'static str,
    /// The interfaces it can hold attached, and the private IPv4 addresses one of them takes.
    interfaces: (i64, i64),
    /// The Gbps one of its network cards sustains and the Gbps it can reach.
    bandwidth: (f64, f64),
    /// The ENA queues one interface of that card is given by default, the queues the whole card
    /// holds and the most one interface of it may be given.
    queues: (i64, i64, i64),
}

/// Rule: the network figures of the eighth generation Intel block storage optimized family are
/// the published ones of each size — the family's own bandwidth column over its host's interface
/// and ENA queue ladders — rather than the size's slice of a 25 Gigabit host.
#[tokio::test]
async fn the_block_storage_optimized_intel_ladder_serves_published_network_figures() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows: the whole ladder of the family. Its host carries 400 Gbps over 384 vCPUs, so each
    // size holds the share its vCPUs come to; the four narrowest sustain that share and burst to
    // the published ceiling of their own row, climbing up to the share the `8xlarge` holds
    // dedicated, and the `48xlarge` holds half the host's 400.
    let rows = [
        Network {
            instance_type: "c8ib.large",
            performance: "Up to 16.66 Gigabit",
            card_performance: "Up to 16.67 Gigabit",
            interfaces: (4, 20),
            bandwidth: (2.083, 16.667),
            queues: (2, 8, 2),
        },
        Network {
            instance_type: "c8ib.xlarge",
            performance: "Up to 20 Gigabit",
            card_performance: "Up to 20 Gigabit",
            interfaces: (4, 30),
            bandwidth: (4.166, 20.0),
            queues: (4, 16, 4),
        },
        Network {
            instance_type: "c8ib.2xlarge",
            performance: "Up to 26.66 Gigabit",
            card_performance: "Up to 26.67 Gigabit",
            interfaces: (4, 30),
            bandwidth: (8.333, 26.667),
            queues: (8, 32, 8),
        },
        Network {
            instance_type: "c8ib.4xlarge",
            performance: "Up to 33.33 Gigabit",
            card_performance: "Up to 33.33 Gigabit",
            interfaces: (8, 50),
            bandwidth: (16.666, 33.333),
            queues: (8, 64, 16),
        },
        Network {
            instance_type: "c8ib.8xlarge",
            performance: "33.33 Gigabit",
            card_performance: "33.33 Gigabit",
            interfaces: (8, 50),
            bandwidth: (33.333, 33.333),
            queues: (16, 128, 32),
        },
        Network {
            instance_type: "c8ib.12xlarge",
            performance: "50 Gigabit",
            card_performance: "50 Gigabit",
            interfaces: (12, 50),
            bandwidth: (50.0, 50.0),
            queues: (16, 192, 64),
        },
        Network {
            instance_type: "c8ib.16xlarge",
            performance: "66.66 Gigabit",
            card_performance: "66.67 Gigabit",
            interfaces: (16, 64),
            bandwidth: (66.666, 66.666),
            queues: (16, 256, 64),
        },
        Network {
            instance_type: "c8ib.24xlarge",
            performance: "100 Gigabit",
            card_performance: "100 Gigabit",
            interfaces: (16, 64),
            bandwidth: (100.0, 100.0),
            queues: (16, 256, 128),
        },
        Network {
            instance_type: "c8ib.32xlarge",
            performance: "133.33 Gigabit",
            card_performance: "133.33 Gigabit",
            interfaces: (16, 64),
            bandwidth: (133.333, 133.333),
            queues: (32, 512, 128),
        },
        Network {
            instance_type: "c8ib.48xlarge",
            performance: "200 Gigabit",
            card_performance: "200 Gigabit",
            interfaces: (24, 64),
            bandwidth: (200.0, 200.0),
            queues: (32, 768, 128),
        },
    ];

    for row in rows {
        let case = row.instance_type;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let reported = required(case, &required(case, &body, "networkInfo"), "networkPerformance");
        assert_eq!(
            reported, row.performance,
            "case {case:?}: expected networkPerformance {:?}, got {reported:?}",
            row.performance
        );

        let (interfaces, addresses) = row.interfaces;
        for (member, expected) in [
            ("maximumNetworkInterfaces", interfaces),
            ("ipv4AddressesPerInterface", addresses),
            // An interface of a type that supports IPv6 takes as many of them as it takes
            // private IPv4 addresses, so the two readings cannot disagree.
            ("ipv6AddressesPerInterface", addresses),
        ] {
            let reported = instance_type_member_number(case, &body, &["networkInfo", member]) as i64;
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {member} {expected}, got {reported}"
            );
        }

        // One card below the size that holds the whole host, carrying the instance's whole
        // network and reporting the published figures both ways.
        let cards = reported_instance_type_list(case, &body, &["networkInfo", "networkCards"]);
        assert_eq!(
            cards.len(),
            1,
            "case {case:?}: expected one network card, got {}",
            cards.len()
        );
        let card = |member: &str| -> f64 {
            instance_type_member_number(case, &body, &["networkInfo", "networkCards", "item", member])
        };
        let reported = required_instance_type_member(
            case,
            &body,
            &["networkInfo", "networkCards", "item", "networkPerformance"],
        );
        assert_eq!(
            reported, row.card_performance,
            "case {case:?}: expected the card's networkPerformance {:?}, got {reported:?}",
            row.card_performance
        );
        let (baseline, peak) = row.bandwidth;
        for (member, expected) in [
            ("baselineBandwidthInGbps", baseline),
            ("peakBandwidthInGbps", peak),
        ] {
            let reported = card(member);
            assert!(
                (reported - expected).abs() < 0.001,
                "case {case:?}: expected the card's {member} {expected}, got {reported}"
            );
        }
        let (default_queues, card_queues, interface_queues) = row.queues;
        for (member, expected) in [
            ("defaultEnaQueueCountPerInterface", default_queues),
            ("maximumEnaQueueCount", card_queues),
            ("maximumEnaQueueCountPerInterface", interface_queues),
            ("maximumNetworkInterfaces", interfaces),
            // No size of the family takes an interface beyond the ones it publishes once those
            // queues are configured, which is a figure of zero rather than an absence.
            ("additionalFlexibleNetworkInterfaces", 0),
        ] {
            let reported =
                instance_type_member_number(case, &body, &["networkInfo", "networkCards", "item", member])
                    as i64;
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the card's {member} {expected}, got {reported}"
            );
        }
    }
}

/// Rule: a size that holds a WHOLE host carries the host's cards — its network on one card per
/// processor socket, an Elastic Fabric Adapter on each of them and its volumes spread over one
/// EBS card per socket — so the instance's column names the host's bandwidth while each card
/// names the share it carries.
#[tokio::test]
async fn the_whole_host_size_reports_one_card_per_processor_socket() {
    let (router, _engine) = super::ec2_query::emulator();

    let case = "c8ib.96xlarge";
    let body = described_instance_type(case, &router, REGION, case).await;
    let network_info = required(case, &body, "networkInfo");
    let reported = required(case, &network_info, "networkPerformance");
    assert_eq!(
        reported, "400 Gigabit",
        "case {case:?}: expected the host's own networkPerformance, got {reported:?}"
    );
    let reported = instance_type_member_number(case, &body, &["networkInfo", "maximumNetworkCards"])
        as i64;
    assert_eq!(
        reported, 2,
        "case {case:?}: expected 2 network cards, got {reported}"
    );
    let cards = reported_instance_type_list(case, &body, &["networkInfo", "networkCards"]);
    assert_eq!(
        cards.len(),
        2,
        "case {case:?}: expected one reported card per physical card, got {}",
        cards.len()
    );
    let reported = required_instance_type_member(
        case,
        &body,
        &["networkInfo", "networkCards", "item", "networkPerformance"],
    );
    assert_eq!(
        reported, "200 Gigabit",
        "case {case:?}: expected the card's own column, got {reported:?}"
    );
    let reported = instance_type_member_number(
        case,
        &body,
        &["networkInfo", "networkCards", "item", "baselineBandwidthInGbps"],
    );
    assert!(
        (reported - 200.0).abs() < 0.001,
        "case {case:?}: expected the card to carry 200 Gbps, got {reported}"
    );
    // The interfaces of the instance are spread over its cards, so one card takes the share of
    // them its own hardware holds.
    let reported = instance_type_member_number(
        case,
        &body,
        &["networkInfo", "networkCards", "item", "maximumNetworkInterfaces"],
    ) as i64;
    assert_eq!(
        reported, 12,
        "case {case:?}: expected one card to take half the instance's interfaces, got {reported}"
    );
    let reported =
        instance_type_member_number(case, &body, &["networkInfo", "efaInfo", "maximumEfaInterfaces"])
            as i64;
    assert_eq!(
        reported, 2,
        "case {case:?}: expected one Elastic Fabric Adapter per card, got {reported}"
    );
    let reported = instance_type_member_number(case, &body, &["ebsInfo", "maximumEbsCards"]) as i64;
    assert_eq!(
        reported, 2,
        "case {case:?}: expected one EBS card per processor socket, got {reported}"
    );
    let cards = reported_instance_type_list(case, &body, &["ebsInfo", "ebsCardSet"]);
    assert_eq!(
        cards.len(),
        2,
        "case {case:?}: expected one ebsCardSet entry per EBS card, got {}",
        cards.len()
    );
}

/// Rule: `VCpuInfo$ValidCores` is the LIST of core counts AWS publishes for the type — every
/// count its hardware is offered with, which is neither one count nor every count up to its
/// default.
#[tokio::test]
async fn valid_cores_is_the_published_list_of_the_type() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows: a list that enumerates counts no step describes, on three sizes of one accelerated
    // family; a list with a step and a floor on the largest virtualized size of two general
    // purpose families; a list with a step alone on three network optimized ones and on the
    // sizes of a block storage optimized ladder whose cores are enabled two at a time; every
    // count on a size below that step; and one count on the size that holds a whole host.
    let rows: [(&str, Vec<i64>); 14] = [
        ("inf2.8xlarge", vec![4, 6, 8, 10, 12, 14, 16]),
        ("inf2.24xlarge", vec![4, 6, 8, 10, 12, 14, 16, 32, 48]),
        ("inf2.48xlarge", vec![4, 8, 12, 16, 20, 24, 28, 32, 64, 96]),
        ("m5.24xlarge", (2..=24).map(|step| step * 2).collect()),
        ("m5d.24xlarge", (2..=24).map(|step| step * 2).collect()),
        ("m5n.24xlarge", (1..=24).map(|step| step * 2).collect()),
        ("m5dn.24xlarge", (1..=24).map(|step| step * 2).collect()),
        ("r5n.24xlarge", (1..=24).map(|step| step * 2).collect()),
        ("c8ib.12xlarge", (1..=24).collect()),
        ("c8ib.24xlarge", (2..=24).map(|step| step * 2).collect()),
        ("c8ib.32xlarge", (2..=32).map(|step| step * 2).collect()),
        ("c8ib.48xlarge", vec![96]),
        ("c8ib.96xlarge", vec![192]),
        ("x1.32xlarge", (1..=16).map(|step| step * 4).collect()),
    ];

    for (instance_type, expected) in rows {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported: Vec<i64> = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"])
            .iter()
            .map(|cores| {
                cores
                    .parse()
                    .unwrap_or_else(|_| panic!("case {case:?}: a core count, got {cores:?}"))
            })
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected validCores {expected:?}, got {reported:?}"
        );
        // Whatever the list, every count in it is one the type's cores can be configured as:
        // at least one and no more than its default.
        let default_cores = instance_type_member_number(case, &body, &["vCpuInfo", "defaultCores"]) as i64;
        assert!(
            reported
                .iter()
                .all(|cores| (1..=default_cores).contains(cores)),
            "case {case:?}: expected every published count within 1..={default_cores}, got \
             {reported:?}"
        );
    }
}

/// Rule: the ENA queues one interface is given by default are the published count of the type's
/// adapter — a figure of the type's own row, not of its vCPUs.
#[tokio::test]
async fn default_ena_queues_per_interface_is_published_per_type() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows: four families on four hosts. The fifth generation network optimized families
    // publish eight queues at every size that shares their host and thirty-two from the first
    // size holding a dedicated share; the previous generation high memory family publishes eight
    // at both of its sizes; the accelerated family sixteen on the two sizes that hold at least
    // half a host; and the eighth generation block storage optimized family a queue per vCPU up
    // to eight, then sixteen and the adapter's thirty-two.
    let rows = [
        ("m5n.2xlarge", 8),
        ("m5dn.2xlarge", 8),
        ("r5n.2xlarge", 8),
        ("m5n.4xlarge", 32),
        ("x1.16xlarge", 8),
        ("x1.32xlarge", 8),
        ("inf2.8xlarge", 8),
        ("inf2.24xlarge", 16),
        ("inf2.48xlarge", 16),
        ("c8ib.large", 2),
        ("c8ib.8xlarge", 16),
        ("c8ib.12xlarge", 16),
        ("c8ib.48xlarge", 32),
    ];

    for (instance_type, expected) in rows {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = instance_type_member_number(
            case,
            &body,
            &[
                "networkInfo",
                "networkCards",
                "item",
                "defaultEnaQueueCountPerInterface",
            ],
        ) as i64;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected defaultEnaQueueCountPerInterface {expected}, got {reported}"
        );
    }
}

/// Rule: a network card of a type offered an Elastic Fabric Adapter takes BOTH forms of it — the
/// adapter that carries an interface's traffic beside the EFA transport and the one that carries
/// that transport alone — while a card of a type offered none takes an ordinary interface only.
#[tokio::test]
async fn a_cards_interface_types_name_both_forms_of_the_adapter() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows: the sizes of three fifth generation network optimized families that hold a whole
    // host — virtualized and bare metal alike — and the two block storage optimized sizes
    // offered an adapter, each beside a size of its own family that is offered none.
    let offered = [
        "m5n.24xlarge",
        "m5n.metal",
        "m5dn.24xlarge",
        "m5dn.metal",
        "r5n.24xlarge",
        "r5n.metal",
        "c8ib.48xlarge",
        "c8ib.96xlarge",
    ];
    for instance_type in offered {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(
            case,
            &body,
            &["networkInfo", "networkCards", "item", "interfaceTypeSet"],
        );
        assert_eq!(
            reported,
            vec!["interface", "efa", "efa-only"],
            "case {case:?}: expected both forms of the adapter beside the interface, got \
             {reported:?}"
        );
        let reported = required(case, &required(case, &body, "networkInfo"), "efaSupported");
        assert_eq!(
            reported, "true",
            "case {case:?}: a type whose card takes an adapter is offered one, got {reported:?}"
        );
    }

    for instance_type in ["m5n.16xlarge", "m5dn.16xlarge", "r5n.16xlarge", "c8ib.8xlarge"] {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(
            case,
            &body,
            &["networkInfo", "networkCards", "item", "interfaceTypeSet"],
        );
        assert_eq!(
            reported,
            vec!["interface"],
            "case {case:?}: a card of a type offered no adapter takes an interface alone, got \
             {reported:?}"
        );
        let reported =
            reported_instance_type_member(case, &body, &["networkInfo", "efaInfo"]);
        assert!(
            reported.is_none(),
            "case {case:?}: a type offered no adapter reports no efaInfo, got {reported:?}"
        );
    }
}
