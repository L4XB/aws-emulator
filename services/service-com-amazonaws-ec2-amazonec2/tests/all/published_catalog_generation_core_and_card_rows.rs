// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for two facts of an instance type that no reading of its
//! NAME yields, driven over the wire this service speaks (`ec2Query`, an
//! `application/x-www-form-urlencoded` POST answered with XML; README.md / OPERATIONS.md "Wire
//! protocol").
//!
//! The rules under test:
//!
//! 1. `VCpuInfo$ValidCores` carries the core counts AWS publishes for the type: a size whose cores
//!    are enabled inside the compute complexes of its processor publishes the counts of ONE complex
//!    and then the multiples of a whole one, which is neither a dense sequence from one nor a list
//!    shifted off the smallest count the hardware is offered with.
//! 2. A type whose network is carried by more than one physical card reports one `NetworkCardInfo`
//!    per card, each with its own index and its own share of the interfaces the type attaches, and
//!    each carrying the bandwidth AWS publishes for ONE card rather than the instance's whole
//!    figure.
//!
//! The rows of each table differ along what its rule generalises over: the width of the compute
//! complex a processor hands its cores out in, and — for the cards — the hardware generation and
//! silicon (an eighth generation Graviton host, an accelerated GPU host, a training host and an
//! eighth generation AMD one) together with the number of cards the type's network sits on, one
//! of which is a single-card size so that no row reads as "every type reports one card".
//!
//! The generation answer these rows sit beside is pinned by
//! `catalog_retired_compute_and_graphics_rows.rs`, and the per-size figures of the frequency- and
//! network-optimized family by `published_frequency_optimized_and_block_storage_rows.rs`; neither
//! is restated here.

use super::ec2_query::{
    self, described_instance_type, instance_type_member_number, reported_instance_type_list,
    reported_network_cards, required_instance_type_member,
};

/// The Region every call here is signed for. The published facts of an instance type are the same
/// in every Region, so one Region covers the rules.
const REGION: &str = "us-west-2";

/// How close two published figures in Gbps have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.0001;

/// Rule 1: the core counts a type publishes are the ones its processor's compute complexes are
/// offered in.
///
/// The figures are the family's own "Optimize CPU options" rows — read here through the catalog
/// `crate::state::instance_type_info` projects — and the two rows span the two complex widths this
/// processor's host is carved into, where the number of complexes is the same and the cores inside
/// one are not.
#[tokio::test]
async fn published_core_counts_are_the_ones_a_compute_complex_is_offered() {
    let (router, _engine) = ec2_query::emulator();
    let rows: Vec<(&str, &str, Vec<i64>)> = vec![
        (
            "the widest size of an AMD host, whose complexes hold 24 cores each",
            "r7a.48xlarge",
            ec2_query::paired_core_counts_in_domains_of(192, 24),
        ),
        (
            "the narrower width of that processor, whose complexes hold 16",
            "r7a.32xlarge",
            ec2_query::paired_core_counts_in_domains_of(128, 16),
        ),
    ];

    for (case, instance_type, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        let expected: Vec<String> = expected.iter().map(i64::to_string).collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish validCores {expected:?}, got \
             {reported:?}"
        );
    }
}

/// Rule 2: a multi-card type reports every card, each with its own index, its share of the
/// interfaces and the bandwidth published for ONE card.
///
/// The figures are the published "Instance types with multiple network cards" rows and each
/// family's network column — read here through the catalog the handler serves from.
#[tokio::test]
async fn every_physical_network_card_is_reported_with_its_own_published_facts() {
    let (router, _engine) = ec2_query::emulator();
    // (case, type, cards, interfaces per card, the Gbps one card carries, its column)
    let rows: [(&str, &str, usize, &str, f64, &str); 4] = [
        (
            "an eighth generation Graviton host whose network sits on two cards",
            "m8gb.48xlarge",
            2,
            "12",
            200.0,
            "200 Gigabit",
        ),
        (
            "an accelerated GPU host whose network sits on four",
            "p4d.24xlarge",
            4,
            "15",
            100.0,
            "100 Gigabit",
        ),
        (
            "a training host whose network sits on eight",
            "trn1.32xlarge",
            8,
            "5",
            100.0,
            "100 Gigabit",
        ),
        (
            "a half-host size of the same generation, whose network sits on one",
            "m8azn.12xlarge",
            1,
            "16",
            100.0,
            "100 Gigabit",
        ),
    ];

    for (case, instance_type, cards, interfaces, card_gbps, column) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported_cards = reported_network_cards(case, &body);
        assert_eq!(
            reported_cards.len(),
            cards,
            "case {case:?}: expected {instance_type} to report {cards} network card(s), got {:?}",
            reported_cards
        );
        let maximum =
            required_instance_type_member(case, &body, &["networkInfo", "maximumNetworkCards"]);
        assert_eq!(
            maximum,
            cards.to_string(),
            "case {case:?}: expected maximumNetworkCards {cards}, got {maximum:?}"
        );
        for (index, card) in reported_cards.iter().enumerate() {
            let reported = card.get("networkCardIndex").map(String::as_str);
            assert_eq!(
                reported,
                Some(index.to_string().as_str()),
                "case {case:?}: expected the card at position {index} to report that index, got \
                 {reported:?}"
            );
            let reported = card.get("maximumNetworkInterfaces").map(String::as_str);
            assert_eq!(
                reported,
                Some(interfaces),
                "case {case:?}: expected card {index} to attach {interfaces} interfaces, got \
                 {reported:?}"
            );
            let reported = card.get("networkPerformance").map(String::as_str);
            assert_eq!(
                reported,
                Some(column),
                "case {case:?}: expected card {index} to publish the column {column:?}, got \
                 {reported:?}"
            );
            for member in ["baselineBandwidthInGbps", "peakBandwidthInGbps"] {
                let reported: f64 = card
                    .get(member)
                    .unwrap_or_else(|| panic!("case {case:?}: card {index} reports no {member}"))
                    .parse()
                    .unwrap_or_else(|_| {
                        panic!("case {case:?}: card {index}'s {member} must be a number")
                    });
                assert!(
                    (reported - card_gbps).abs() < FIGURE_TOLERANCE,
                    "case {case:?}: expected card {index} to carry {member} {card_gbps}, got \
                     {reported}"
                );
            }
        }
        // The interfaces of the instance are the ones its cards attach between them: an interface
        // is attached to ONE card, so the counts cannot be read as the instance's figure repeated.
        let total =
            instance_type_member_number(case, &body, &["networkInfo", "maximumNetworkInterfaces"]);
        let per_card: f64 = interfaces.parse().expect("the table's figure is a number");
        assert!(
            (total - per_card * cards as f64).abs() < FIGURE_TOLERANCE,
            "case {case:?}: expected the {cards} card(s) of {instance_type} to attach the \
             instance's {total} interfaces between them, each taking {per_card}"
        );
    }
}
