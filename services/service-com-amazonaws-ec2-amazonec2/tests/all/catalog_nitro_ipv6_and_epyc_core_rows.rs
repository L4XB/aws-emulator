// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` reports about a type's IPv6 support, the core counts its
//! processor offers and the ENA queues its network card hands out, driven over the wire the
//! service speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST answered with XML;
//! README.md / OPERATIONS.md "Wire protocol").
//!
//! THE RULES these tables span, each a fact of the type's HARDWARE rather than of its place on
//! its family's ladder:
//!
//! * IPv6 reaches every instance type built on the AWS Nitro System, whether or not the type is
//!   the current generation of its family, and among the pre-Nitro families only the ones AWS
//!   names; an interface of a type that supports it takes as many IPv6 addresses as it takes
//!   private IPv4 ones, and one of a type that does not takes none at all.
//! * The core counts a type can be configured with are the ones its PROCESSOR offers: the AMD
//!   EPYC 7R32 enables them a core at a time inside one compute complex of four and a whole
//!   complex beyond it, so every size built on it — with local NVMe devices or without —
//!   publishes every count up to four and then the multiples of four up to its own.
//! * A network card reports the ENA queues its own adapter hands out: the queues one interface
//!   is given by default and the queues the whole card holds are published per size of the host,
//!   not counted off the size's vCPUs.
//! * Hibernation is offered where the published prerequisites name the family AND the size, so a
//!   width they leave out is offered none however far its memory is under the bound they set.
//!
//! The rows below cover each rule over the shapes it generalises over: both hypervisors, the
//! previous and the current generation, x86 and Graviton, and the narrow sizes, the ones that
//! hold a socket, a whole host and the bare metal ones — including types no report of this
//! defect named (`c5.large`, `c5ad.24xlarge`, `c8in.4xlarge`, `c6i.24xlarge`).

use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeMap;

use super::ec2_query::{
    described_instance_type, instance_type_member_number, reported_instance_type_list,
    required_instance_type_member,
};

/// The Region every call here is signed for; an instance type is a fact of the catalog, the
/// same in each.
const REGION: &str = "us-east-1";

/// The body `DescribeInstanceTypes` answers for exactly one instance type.
async fn described(case: &str, router: &MultiServiceRouter, instance_type: &str) -> String {
    described_instance_type(case, router, REGION, instance_type).await
}

/// The IPv6 rows: (the case, the type, whether AWS offers IPv6 addresses on it).
///
/// The types AWS reports as previous generation while still running on the Nitro System are the
/// case the rule turns on, so the table carries x86 and Graviton ones of several generations
/// beside the pre-Nitro families AWS names on its IPv6 page (C3, C4, D2, I2, R3, and the fourth
/// generation general purpose and memory optimized families) and the pre-Nitro families it does
/// not name.
const IPV6_ROWS: &[(&str, &str, bool)] = &[
    // Nitro, and reported as the previous generation of its family: the whole C5 ladder, from
    // the size that shares a host through the two-socket sizes to the bare metal one.
    ("a Nitro size of a previous generation family", "c5.large", true),
    ("a wider size of it", "c5.12xlarge", true),
    ("the bare metal size of it", "c5.metal", true),
    // The same, on other previous generation Nitro families: AMD x86, and Graviton of two
    // generations.
    ("a previous generation AMD Nitro size", "c5a.4xlarge", true),
    ("a previous generation general purpose Nitro size", "m5.4xlarge", true),
    ("the first Graviton family", "a1.medium", true),
    ("a Graviton2 network optimized size", "c6gn.medium", true),
    // Nitro and current generation, which the same rule already answered.
    ("a current generation Nitro size", "c8in.12xlarge", true),
    // Pre-Nitro, and named on the IPv6 page: the third and fourth generation families.
    ("a pre-Nitro family the page names", "c3.large", true),
    ("another one", "c4.2xlarge", true),
    ("a fourth generation general purpose size", "m4.large", true),
    ("a fourth generation memory optimized size", "r4.large", true),
    ("the dense HDD storage family", "d2.xlarge", true),
    // Pre-Nitro and NOT named on it, which is where IPv6 stops: an interface of such a type
    // takes no IPv6 address at all, which is a figure rather than an absence.
    ("a pre-Nitro family the page leaves out", "m3.medium", false),
    ("the oldest general purpose family", "m1.small", false),
    ("the oldest compute optimized family", "c1.medium", false),
];

/// Rule: a Nitro type reports IPv6 whatever its generation, a pre-Nitro one only where AWS names
/// its family, and the addresses one interface takes follow that answer.
#[tokio::test]
async fn ipv6_is_reported_for_every_nitro_type_whatever_its_generation() {
    let (router, _engine) = super::ec2_query::emulator();

    for (case, instance_type, offered) in IPV6_ROWS {
        let body = described(case, &router, instance_type).await;
        let supported = required_instance_type_member(case, &body, &["networkInfo", "ipv6Supported"]);
        assert_eq!(
            supported,
            offered.to_string(),
            "case {case:?}: expected ipv6Supported {offered} for {instance_type}, got \
             {supported:?}"
        );
        let ipv4 =
            instance_type_member_number(case, &body, &["networkInfo", "ipv4AddressesPerInterface"]);
        let ipv6 =
            instance_type_member_number(case, &body, &["networkInfo", "ipv6AddressesPerInterface"]);
        // An interface of a type that supports IPv6 takes as many IPv6 addresses as it takes
        // private IPv4 ones; one of a type that does not takes none.
        let expected = if *offered { ipv4 } else { 0.0 };
        assert_eq!(
            ipv6, expected,
            "case {case:?}: expected ipv6AddressesPerInterface {expected} beside \
             ipv4AddressesPerInterface {ipv4} for {instance_type}, got {ipv6}"
        );
    }
}

/// The cores of one compute complex of the AMD EPYC 7R32, the processor the fifth generation AMD
/// compute optimized ladder is built on.
const EPYC_ROME_CORES_PER_COMPLEX: i64 = 4;

/// The core-count rows: (the case, the type, the cores it has).
///
/// Both families built on that one processor — the plain ladder and the one with local NVMe
/// devices — at every width of it, so the rule is read off the PROCESSOR rather than off one
/// family's rows.
const EPYC_ROME_ROWS: &[(&str, &str, i64)] = &[
    ("one core, so one count", "c5a.large", 1),
    ("below a whole complex", "c5a.xlarge", 2),
    ("exactly one complex", "c5a.2xlarge", 4),
    ("two complexes", "c5a.4xlarge", 8),
    ("four complexes", "c5a.8xlarge", 16),
    ("six complexes", "c5a.12xlarge", 24),
    ("eight complexes", "c5a.16xlarge", 32),
    ("the size that holds the whole processor", "c5a.24xlarge", 48),
    // The same processor with local NVMe devices under it, which changes no core count.
    ("the NVMe sibling at one complex", "c5ad.2xlarge", 4),
    ("the NVMe sibling at four complexes", "c5ad.8xlarge", 16),
    ("the NVMe sibling that holds the processor", "c5ad.24xlarge", 48),
];

/// Rule: a size built on the EPYC 7R32 publishes every core count up to one complex's four and
/// then the multiples of four up to its own — and the Intel ladder of the same generation, whose
/// counts go up in twos, is untouched by that fact of another processor.
#[tokio::test]
async fn the_epyc_rome_ladder_publishes_the_core_counts_of_its_complexes() {
    let (router, _engine) = super::ec2_query::emulator();

    for (case, instance_type, cores) in EPYC_ROME_ROWS {
        let expected: Vec<i64> = (1..=*cores)
            .filter(|count| {
                *count <= EPYC_ROME_CORES_PER_COMPLEX || count % EPYC_ROME_CORES_PER_COMPLEX == 0
            })
            .collect();
        let reported = published_cores(case, &router, instance_type).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected validCores {expected:?} for {instance_type}, got {reported:?}"
        );
        let default = instance_type_member_number(
            case,
            &described(case, &router, instance_type).await,
            &["vCpuInfo", "defaultCores"],
        ) as i64;
        assert_eq!(
            reported.last().copied(),
            Some(default),
            "case {case:?}: the published counts of {instance_type} end at its {default} cores, \
             got {reported:?}"
        );
    }

    // The Intel ladder of the same generation: its counts go up in twos, so the complex rule
    // reaches no type it is not a fact of.
    let case = "the Intel ladder of the same generation";
    let reported = published_cores(case, &router, "c5.4xlarge").await;
    assert_eq!(
        reported,
        vec![2, 4, 6, 8],
        "case {case:?}: expected the even counts of c5.4xlarge, got {reported:?}"
    );
}

/// The core counts one instance type publishes, in the order it reported them.
async fn published_cores(case: &str, router: &MultiServiceRouter, instance_type: &str) -> Vec<i64> {
    let body = described(case, router, instance_type).await;
    reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"])
        .iter()
        .map(|count| {
            count
                .parse()
                .unwrap_or_else(|_| panic!("case {case:?}: a core count, got {count:?}"))
        })
        .collect()
}

/// The ENA queue rows of the eighth generation Intel network optimized family: (the case, the
/// type, the queues one interface is given by default, the queues its card holds, the interfaces
/// that card takes).
///
/// The whole ladder, because what the rule denies is reading any of the three off the size's
/// vCPUs: the per-vCPU count stops at eight, so the sizes from the `8xlarge` up would all report
/// the same eight queues per interface where the adapter hands out sixteen and then thirty-two.
const C8IN_QUEUE_ROWS: &[(&str, &str, i64, i64, i64)] = &[
    ("the narrowest size", "c8in.large", 2, 8, 4),
    ("one step up", "c8in.xlarge", 4, 16, 4),
    ("two steps up", "c8in.2xlarge", 8, 32, 4),
    ("the widest size still given a queue per vCPU", "c8in.4xlarge", 8, 64, 8),
    ("the size the adapter's own count starts at", "c8in.8xlarge", 16, 128, 10),
    ("a size of one socket", "c8in.12xlarge", 16, 192, 12),
    ("a wider one", "c8in.16xlarge", 16, 256, 16),
    ("a two-socket size", "c8in.24xlarge", 16, 256, 16),
    ("the size the doubled count starts at", "c8in.32xlarge", 32, 512, 16),
    ("the size that holds a whole host", "c8in.48xlarge", 32, 768, 24),
];

/// Rule: the ENA queues a card reports are the published figures of its adapter at that size,
/// and the card holds no more interfaces than the type publishes.
#[tokio::test]
async fn the_network_card_reports_the_published_queue_figures_of_its_adapter() {
    let (router, _engine) = super::ec2_query::emulator();

    for (case, instance_type, default_per_interface, per_card, interfaces) in C8IN_QUEUE_ROWS {
        let body = described(case, &router, instance_type).await;
        let cards = network_cards(case, &body);
        assert_eq!(
            cards.len(),
            1,
            "case {case:?}: expected one network card on {instance_type}, got {cards:?}"
        );
        for (member, expected) in [
            ("defaultEnaQueueCountPerInterface", default_per_interface),
            ("maximumEnaQueueCount", per_card),
            ("maximumNetworkInterfaces", interfaces),
        ] {
            let reported = cards[0].get(member).cloned().unwrap_or_else(|| {
                panic!("case {case:?}: no <{member}> on the card of {instance_type}, got {body}")
            });
            assert_eq!(
                reported,
                expected.to_string(),
                "case {case:?}: expected {member} {expected} on {instance_type}, got {reported:?}"
            );
        }
        // The card is the instance's whole adapter, so the interfaces it takes are the ones the
        // instance publishes.
        let reported = instance_type_member_number(
            case,
            &body,
            &["networkInfo", "maximumNetworkInterfaces"],
        ) as i64;
        assert_eq!(
            reported, *interfaces,
            "case {case:?}: expected maximumNetworkInterfaces {interfaces} on {instance_type}, \
             got {reported}"
        );
    }
}

/// Every `<item>` of the reported instance type's `networkCards` list, each as its member names
/// and their text.
fn network_cards(case: &str, body: &str) -> Vec<BTreeMap<String, String>> {
    let parsed = super::wire::document(case, body);
    let item = parsed
        .descendants()
        .find(|node| node.is_element() && super::wire::child(*node, "instanceType").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no reported instance type in {body}"));
    let cards = super::wire::child(item, "networkInfo")
        .and_then(|network| super::wire::child(network, "networkCards"))
        .unwrap_or_else(|| panic!("case {case:?}: no networkCards reported, got {body}"));
    cards
        .children()
        .filter(roxmltree::Node::is_element)
        .map(|card| {
            card.children()
                .filter(roxmltree::Node::is_element)
                .map(|member| {
                    (
                        member.tag_name().name().to_string(),
                        member.text().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .collect()
}

/// The hibernation rows: (the case, the type, whether hibernation is offered on it).
///
/// The AMD compute optimized family of the sixth generation, whose `12xlarge` the published
/// prerequisites leave out, beside the widths around it and the Intel family of the same
/// generation at the same two widths, where the memory bound alone decides.
const HIBERNATION_ROWS: &[(&str, &str, bool)] = &[
    ("a narrow size of a named family", "c6a.large", true),
    ("a wider one", "c6a.8xlarge", true),
    ("the one width the prerequisites leave out", "c6a.12xlarge", false),
    ("the width above it, which they name", "c6a.16xlarge", true),
    ("a size whose memory passes the bound", "c6a.24xlarge", false),
    ("the Intel sibling at the width left out of the AMD one", "c6i.12xlarge", true),
    ("the Intel sibling above the memory bound", "c6i.24xlarge", false),
];

/// Rule: hibernation follows the published prerequisites — the family, the SIZE and the memory
/// bound — rather than the memory bound alone.
#[tokio::test]
async fn hibernation_follows_the_published_family_size_and_memory_bound() {
    let (router, _engine) = super::ec2_query::emulator();

    for (case, instance_type, offered) in HIBERNATION_ROWS {
        let body = described(case, &router, instance_type).await;
        let reported = required_instance_type_member(case, &body, &["hibernationSupported"]);
        let memory = instance_type_member_number(case, &body, &["memoryInfo", "sizeInMiB"]);
        assert_eq!(
            reported,
            offered.to_string(),
            "case {case:?}: expected hibernationSupported {offered} for {instance_type} at \
             {memory} MiB, got {reported:?}"
        );
    }
}
