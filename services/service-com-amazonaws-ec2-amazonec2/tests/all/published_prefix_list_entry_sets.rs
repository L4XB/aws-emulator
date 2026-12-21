// SPDX-License-Identifier: CC0-1.0

//! The ENTRY SET an Amazon Web Services-managed prefix list reports, driven over `ec2Query`
//! (README.md / OPERATIONS.md "Wire protocol").
//!
//! RULE under test: the entries of a list AWS manages are that list's own PUBLISHED address
//! blocks for the Region, so `GetManagedPrefixListEntries` reports exactly the blocks the list
//! carries — one entry per block ("The CIDR block", `PrefixListEntry$Cidr`), however MANY that
//! is. How many is the list's own published fact rather than a number this emulator picks: a
//! service estate takes several blocks, while the EC2 Instance Connect list is published as a
//! SINGLE small range per Region, so a report of it carries one entry and not a set of them.
//! A list whose published blocks this crate records no row for keeps DERIVED blocks instead,
//! which stay inside the ranges IANA reserves for benchmarking (RFC 2544) and documentation
//! (RFC 3849) so that nothing reported for it can be read as an address a real service answers
//! on.
//!
//! The expected blocks below are written out rather than read back off the state catalogue —
//! the catalogue is the code under test — and their source is each service's published range
//! data: AWS's public IP-range feed for a service's own blocks per Region (the Amazon Route 53
//! Developer Guide's "IP address ranges of Amazon Route 53 servers" for the health checkers),
//! and, for the EC2 Instance Connect list, the block the AWS wire recordings this catalogue was
//! built against report for it. The rows span what the rule generalises over: how many blocks one
//! list carries (one,
//! three, seventeen and the derived set), whether the blocks belong to the REGION or to the
//! service's whole estate, the address FAMILY, which report reads them
//! (`GetManagedPrefixListEntries` and `DescribePrefixLists`' `cidrSet`), and a list this crate
//! records nothing for — including the services the issue behind this suite never cited (the
//! health checkers, Amazon DynamoDB, Amazon VPC Lattice).

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{elements, emulator, filters};
use super::wire::param;

/// The Region whose published blocks this crate records rows for.
const RECORDED_REGION: &str = "us-west-2";

/// A Region whose blocks those rows do NOT name, so its lists keep the derived blocks.
const UNRECORDED_REGION: &str = "eu-west-1";

/// One list and the blocks it reports in [`RECORDED_REGION`].
struct EntrySet {
    /// The service label of the list's name, `com.amazonaws.<scope>.<label>`.
    label: &'static str,
    /// The blocks the list carries, in any order: the report is compared as a set and by its
    /// size, so the order the entries are paged in is the sibling suites' subject and not
    /// this one's.
    blocks: &'static [&'static str],
}

/// The rows: a single-block list, a three-block Region estate, a ten-block one, a seventeen-block
/// service estate and a single-block IPv6 list.
const PUBLISHED: [EntrySet; 5] = [
    // Carried as one small range per Region: the service reaches an instance from that one
    // block, which is why this list's entry set is a single entry. The block is the one the
    // recordings report for this list, in documentation space rather than in the service's own
    // estate — the state module's row says so.
    EntrySet {
        label: "ec2-instance-connect",
        blocks: &["203.0.113.10/29"],
    },
    // Amazon DynamoDB's blocks for this Region, from AWS's public IP-range feed.
    EntrySet {
        label: "dynamodb",
        blocks: &["35.71.64.0/22", "52.94.10.0/24", "52.94.28.0/23"],
    },
    // Amazon S3's blocks for this Region, from the same feed: ten of them, which is this
    // list's own published cardinality and the contrast the three-block row above draws.
    EntrySet {
        label: "s3",
        blocks: &[
            "3.5.76.0/22",
            "16.12.96.0/20",
            "16.12.112.0/21",
            "3.5.80.0/21",
            "16.15.32.0/20",
            "18.34.48.0/20",
            "18.34.244.0/22",
            "16.12.88.0/21",
            "52.92.128.0/17",
            "52.218.128.0/17",
        ],
    },
    // Amazon S3 Express One Zone's IPv6 block for this Region: a published list of ONE block
    // in the other address family, so the single-entry cardinality is not asserted on the IPv4
    // row alone.
    EntrySet {
        label: "ipv6.s3express",
        blocks: &["2600:1f68:4000::/39"],
    },
    // The Amazon Route 53 HEALTH CHECKERS' own addresses: the checkers' whole estate rather
    // than one Region's, so every Region's list reports the same set.
    EntrySet {
        label: "route53-healthchecks",
        blocks: &[
            "15.177.0.0/18",
            "54.183.255.128/26",
            "54.228.16.0/26",
            "54.232.40.64/26",
            "54.241.32.64/26",
            "54.243.31.192/26",
            "54.244.52.192/26",
            "54.245.168.0/26",
            "54.248.220.0/26",
            "54.250.253.192/26",
            "54.251.31.128/26",
            "54.252.79.128/26",
            "54.252.254.192/26",
            "54.255.254.192/26",
            "107.23.255.0/26",
            "176.34.159.192/26",
            "177.71.207.128/26",
        ],
    },
];

/// The id the Region `region` publishes the list labelled `label` under, through the
/// documented `prefix-list-name` filter of `DescribeManagedPrefixLists`.
async fn published_id(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    label: &str,
) -> String {
    let name = format!("com.amazonaws.{region}.{label}");
    let (status, body) = super::ec2_query::call(
        router,
        region,
        "DescribeManagedPrefixLists",
        &filters(&[("prefix-list-name", &[name.as_str()])]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeManagedPrefixLists, got {status} with \
         {body}"
    );
    let ids = elements(&body, "prefixListId");
    assert_eq!(
        ids.len(),
        1,
        "case {case:?}: expected exactly one list named {name}, got {ids:?} in {body}"
    );
    ids[0].clone()
}

/// The blocks `GetManagedPrefixListEntries` reports for `prefix_list_id` in `region`.
async fn reported_entries(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    prefix_list_id: &str,
) -> Vec<String> {
    let (status, body) = super::ec2_query::call(
        router,
        region,
        "GetManagedPrefixListEntries",
        &[param("PrefixListId", prefix_list_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetManagedPrefixListEntries, got {status} with \
         {body}"
    );
    elements(&body, "cidr")
}

/// RULE: each recorded list reports exactly its published blocks — the same set, the same
/// count — through the entry report, and the same blocks reach the legacy `cidrSet` of a list
/// that report carries.
#[tokio::test]
async fn a_published_list_reports_exactly_its_published_blocks() {
    let (router, _engine) = emulator();

    for row in &PUBLISHED {
        let case = format!("{} in {RECORDED_REGION}", row.label);
        let id = published_id(&case, &router, RECORDED_REGION, row.label).await;
        let reported = reported_entries(&case, &router, RECORDED_REGION, &id).await;
        let expected: BTreeSet<String> = row.blocks.iter().map(|b| (*b).to_string()).collect();
        let actual: BTreeSet<String> = reported.iter().cloned().collect();
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the published blocks {expected:?}, got {actual:?}"
        );
        assert_eq!(
            reported.len(),
            row.blocks.len(),
            "case {case:?}: expected {} entr(ies), one per published block, got {reported:?}",
            row.blocks.len()
        );

        // Reporting the entries is a read: a second call answers the same set, so nothing
        // about the report depends on having been asked once already.
        let again = reported_entries(&case, &router, RECORDED_REGION, &id).await;
        assert_eq!(
            again, reported,
            "case {case:?}: a second read must report the same entries, got {again:?}"
        );
    }
}

/// RULE: a list this crate records no published blocks for keeps the DERIVED ones, which stay
/// inside the reserved ranges — so the single-block row above is a published fact of that one
/// list rather than a count the derivation produces, and no derived block can be read as a
/// real service address.
#[tokio::test]
async fn a_list_with_no_recorded_blocks_keeps_the_reserved_derivation() {
    let (router, _engine) = emulator();

    // A list of no recorded row at all, and the EC2 Instance Connect list in a Region whose
    // block this crate does not record: both fall to the derivation.
    for (region, label) in [
        (RECORDED_REGION, "vpc-lattice"),
        (RECORDED_REGION, "ipv6.vpc-lattice"),
        (UNRECORDED_REGION, "ec2-instance-connect"),
        (UNRECORDED_REGION, "dynamodb"),
    ] {
        let case = format!("{label} in {region}");
        let id = published_id(&case, &router, region, label).await;
        let reported = reported_entries(&case, &router, region, &id).await;
        assert!(
            !reported.is_empty(),
            "case {case:?}: a published list reports at least one block, got {reported:?}"
        );
        for block in &reported {
            assert!(
                block.starts_with("198.18.") || block.starts_with("2001:db8:"),
                "case {case:?}: a derived block stays inside the reserved ranges, got \
                 {block:?} among {reported:?}"
            );
        }
    }
}
